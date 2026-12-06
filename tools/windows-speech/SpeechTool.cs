// Windows 自带 SAPI 的离线 TTS / ASR 小工具。
//
// 这个程序只依赖 .NET Framework 4.x 的 System.Speech，不下载模型、不联网。
// 服务端通过它把 Windows 本机语音能力接到 TtsPort / TranscriptionPort。
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Speech.Recognition;
using System.Speech.Synthesis;
using System.Text;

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
}
