// Windows 自带 SAPI 的离线 TTS / ASR 小工具。
//
// 这个程序只依赖 .NET Framework 4.x 的 System.Speech，不下载模型、不联网。
// 服务端通过它把 Windows 本机语音能力接到 TtsPort / TranscriptionPort。
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Speech.AudioFormat;
using System.Speech.Recognition;
using System.Speech.Synthesis;
using System.Text;
using System.Threading;

internal static class SpeechTool
{
    private static int Main(string[] args)
    {
        try
        {
            if (args.Length == 0)
            {
                Usage();
                return 2;
            }

            switch (args[0])
            {
                case "probe":
                    return Probe();
                case "tts":
                    return TextToSpeech(args);
                case "asr":
                    return SpeechToText(args);
                case "stream":
                    return StreamToText(args);
                default:
                    Usage();
                    return 2;
            }
        }
        catch (Exception error)
        {
            Console.Error.WriteLine(error);
            return 1;
        }
    }

    private static void Usage()
    {
        Console.Error.WriteLine("usage:");
        Console.Error.WriteLine("  SpeechTool.exe probe");
        Console.Error.WriteLine("  SpeechTool.exe tts <text-file> <wav> [voice] [speed]");
        Console.Error.WriteLine("  SpeechTool.exe asr <wav> <text-file> [language]");
        Console.Error.WriteLine("  SpeechTool.exe stream [language]   # stdin: 16 kHz mono s16le PCM");
    }

    private static int Probe()
    {
        var voices = new List<string>();
        using (var synth = new SpeechSynthesizer())
        {
            voices.AddRange(synth.GetInstalledVoices()
                .Where(v => v.Enabled)
                .Select(v => v.VoiceInfo.Name));
        }
        var recognizers = SpeechRecognitionEngine.InstalledRecognizers()
            .Select(r => r.Culture.Name)
            .Distinct()
            .ToList();

        Console.WriteLine("TTS=" + (voices.Count > 0 ? "1" : "0"));
        Console.WriteLine("ASR=" + (recognizers.Count > 0 ? "1" : "0"));
        Console.WriteLine("VOICES=" + string.Join("|", voices));
        Console.WriteLine("RECOGNIZERS=" + string.Join("|", recognizers));
        return voices.Count > 0 || recognizers.Count > 0 ? 0 : 1;
    }

    private static int TextToSpeech(string[] args)
    {
        if (args.Length < 3)
        {
            Usage();
            return 2;
        }
        var textPath = args[1];
        var outputPath = args[2];
        var requestedVoice = args.Length > 3 ? args[3] : "";
        var speed = 1.0;
        if (args.Length > 4)
        {
            double.TryParse(args[4], NumberStyles.Float, CultureInfo.InvariantCulture, out speed);
            if (speed <= 0) speed = 1.0;
        }

        var text = File.ReadAllText(textPath, Encoding.UTF8);
        using (var synth = new SpeechSynthesizer())
        {
            SelectVoice(synth, requestedVoice);
            var rate = (int)Math.Round((speed - 1.0) * 5.0);
            synth.Rate = Math.Max(-10, Math.Min(10, rate));
            synth.SetOutputToWaveFile(outputPath);
            synth.Speak(text);
        }
        return 0;
    }

    private static void SelectVoice(SpeechSynthesizer synth, string requested)
    {
        var installed = synth.GetInstalledVoices()
            .Where(v => v.Enabled)
            .Select(v => v.VoiceInfo.Name)
            .ToList();
        var wanted = (requested ?? "").Trim();
        if (wanted.Length == 0 || wanted.Equals("default", StringComparison.OrdinalIgnoreCase)
            || wanted.Equals("alloy", StringComparison.OrdinalIgnoreCase))
        {
            wanted = installed.FirstOrDefault(name =>
                name.IndexOf("Huihui", StringComparison.OrdinalIgnoreCase) >= 0)
                ?? installed.FirstOrDefault();
        }
        if (!string.IsNullOrEmpty(wanted) && installed.Contains(wanted, StringComparer.OrdinalIgnoreCase))
        {
            synth.SelectVoice(wanted);
            return;
        }
        // 未知音色（例如角色卡里写的是在线服务音色）回落到本机中文女声，
        // 不把整条 TTS 请求打失败。
        var fallback = installed.FirstOrDefault(name =>
            name.IndexOf("Huihui", StringComparison.OrdinalIgnoreCase) >= 0)
            ?? installed.FirstOrDefault();
        if (!string.IsNullOrEmpty(fallback))
        {
            synth.SelectVoice(fallback);
        }
    }

    private static int SpeechToText(string[] args)
    {
        if (args.Length < 3)
        {
            Usage();
            return 2;
        }
        var wavPath = args[1];
        var outputPath = args[2];
        var language = args.Length > 3 ? args[3] : "zh-CN";
        CultureInfo culture;
        try
        {
            culture = new CultureInfo(language);
        }
        catch (CultureNotFoundException)
        {
            culture = new CultureInfo("zh-CN");
        }

        // 顺序很重要：先 SetInputToWaveFile，再 LoadGrammar。反过来的话
        // System.Speech 会丢掉输入源，Recognize() 报“No audio input”。
        using (var engine = new SpeechRecognitionEngine(culture))
        {
            engine.SetInputToWaveFile(wavPath);
            engine.LoadGrammar(new DictationGrammar());
            var builder = new StringBuilder();
            // 一段 WAV 里可能有多句话；逐句识别直到文件结束。文件尾会抛
            // InvalidOperationException，这是 System.Speech 的正常结束信号。
            for (var i = 0; i < 256; i++)
            {
                RecognitionResult result;
                try
                {
                    result = engine.Recognize(TimeSpan.FromSeconds(10));
                }
                catch (InvalidOperationException)
                {
                    break;
                }
                if (result == null) break;
                if (builder.Length > 0) builder.Append(' ');
                builder.Append(result.Text);
            }
            File.WriteAllText(outputPath, builder.ToString(), new UTF8Encoding(false));
        }
        return 0;
    }

    // 真流式识别：stdin 持续写入 16 kHz 单声道 16 bit PCM，stdout 逐行输出
    // PARTIAL/FINAL/DONE。SAPI 的 SetInputToAudioStream 会在流结束时完成，
    // 所以这里用一个可增长、读取时阻塞到填满缓冲的 Stream，避免把“暂时没
    // 有新音频”误判成文件结束。
    private static int StreamToText(string[] args)
    {
        var language = args.Length > 1 ? args[1] : "zh-CN";
        CultureInfo culture;
        try
        {
            culture = new CultureInfo(language);
        }
        catch (CultureNotFoundException)
        {
            culture = new CultureInfo("zh-CN");
        }
        Console.OutputEncoding = new UTF8Encoding(false);

        var stream = new GrowingStream();
        // 先灌 1 秒静音，保证 SAPI 建立输入时流不是零长度；真实麦克风数据
        // 随后持续写入。
        stream.Append(new byte[32000], 0, 32000);
        var reader = new Thread(() =>
        {
            var input = Console.OpenStandardInput();
            var buffer = new byte[8192];
            int n;
            while ((n = input.Read(buffer, 0, buffer.Length)) > 0)
            {
                stream.Append(buffer, 0, n);
            }
            stream.Complete();
        });
        reader.IsBackground = true;
        reader.Start();

        var done = new ManualResetEventSlim(false);
        using (var engine = new SpeechRecognitionEngine(culture))
        {
            engine.SetInputToAudioStream(
                stream,
                new SpeechAudioFormatInfo(16000, AudioBitsPerSample.Sixteen, AudioChannel.Mono));
            engine.LoadGrammar(new DictationGrammar());
            engine.SpeechHypothesized += (sender, e) => Emit("PARTIAL", e.Result.Text);
            engine.SpeechRecognized += (sender, e) => Emit("FINAL", e.Result.Text);
            engine.RecognizeCompleted += (sender, e) =>
            {
                Emit("DONE", e.Error == null ? "" : e.Error.Message);
                done.Set();
            };
            engine.RecognizeAsync(RecognizeMode.Multiple);
            done.Wait(TimeSpan.FromMinutes(10));
            try
            {
                engine.RecognizeAsyncCancel();
            }
            catch (InvalidOperationException)
            {
            }
        }
        return 0;
    }

    private static void Emit(string kind, string text)
    {
        var clean = (text ?? "").Replace('\r', ' ').Replace('\n', ' ').Trim();
        Console.WriteLine(kind + "\t" + clean);
        Console.Out.Flush();
    }

    private sealed class GrowingStream : Stream
    {
        private readonly object gate = new object();
        private byte[] data = new byte[1 << 20];
        private int length;
        private int position;
        private bool eof;

        public override bool CanRead { get { return true; } }
        // 保持可 seek 的语义；SAPI 初始化时会 Seek(0, Current)，但不依赖
        // 真正的随机访问。流只在 Complete() 之后才报告结束。
        public override bool CanSeek { get { return true; } }
        public override bool CanWrite { get { return false; } }
        public override long Length
        {
            get { lock (gate) { return eof ? length : Math.Max(length, 32000 * 60); } }
        }
        public override long Position
        {
            get { lock (gate) { return position; } }
            set { lock (gate) { position = (int)value; } }
        }

        public void Append(byte[] buffer, int offset, int count)
        {
            lock (gate)
            {
                Ensure(length + count);
                Buffer.BlockCopy(buffer, offset, data, length, count);
                length += count;
                Monitor.PulseAll(gate);
            }
        }

        public void Complete()
        {
            lock (gate)
            {
                eof = true;
                Monitor.PulseAll(gate);
            }
        }

        public override int Read(byte[] buffer, int offset, int count)
        {
            lock (gate)
            {
                // 必须凑满 SAPI 请求的长度；返回短读会被它当成流结束。
                while (position + count > length && !eof)
                {
                    Monitor.Wait(gate, 250);
                }
                if (position >= length && eof) return 0;
                var n = Math.Min(count, length - position);
                Buffer.BlockCopy(data, position, buffer, offset, n);
                position += n;
                return n;
            }
        }

        public override long Seek(long offset, SeekOrigin origin)
        {
            lock (gate)
            {
                long target = origin == SeekOrigin.Begin
                    ? offset
                    : origin == SeekOrigin.Current ? position + offset : length + offset;
                if (target < 0) throw new IOException("negative seek");
                position = (int)Math.Min(target, length);
                return position;
            }
        }

        public override void Flush()
        {
        }

        public override void SetLength(long value)
        {
            throw new NotSupportedException();
        }

        public override void Write(byte[] buffer, int offset, int count)
        {
            throw new NotSupportedException();
        }

        private void Ensure(int needed)
        {
            if (needed <= data.Length) return;
            var size = data.Length;
            while (size < needed) size *= 2;
            Array.Resize(ref data, size);
        }
    }
}
