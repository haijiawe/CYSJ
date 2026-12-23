// Agent 语音 · 麦克风/扬声器设备枚举、选择记忆与输出设备切换。
import { errorMessage, toast } from "./shared.ts";

export const INPUT_DEVICE_KEY = "cysj_voice_input_device";
export const OUTPUT_DEVICE_KEY = "cysj_voice_output_device";
export function storedDeviceId(key: string) {
  try {
    return String(localStorage.getItem(key) || "").trim();
  } catch (_: unknown) {
    return "";
  }
}

export function saveDeviceId(key: string, value: string) {
  try {
    if (value) localStorage.setItem(key, value);
    else localStorage.removeItem(key);
  } catch (_: unknown) {
    // 隐私模式下 localStorage 可能不可写；设备仍按当前会话使用。
  }
}

export function fillDeviceSelect(select: HTMLSelectElement | null, devices: MediaDeviceInfo[], kind: "input" | "output", current: string) {
  if (!select) return;
  const defaultLabel = kind === "input" ? "系统默认麦克风" : "系统默认扬声器";
  select.replaceChildren();
  const fallback = document.createElement("option");
  fallback.value = "";
  fallback.textContent = defaultLabel;
  select.append(fallback);
  devices.forEach((device, index) => {
    // 未授权时 Chromium 会返回 deviceId 为空的占位设备；选它等于选默认设备，
    // 不能当成一个可选设备，否则列表里会出现两个“系统默认”。
    if (!String(device.deviceId || "").trim()) return;
    const option = document.createElement("option");
    option.value = device.deviceId;
    option.textContent = device.label?.trim() || `${kind === "input" ? "麦克风" : "扬声器"} ${index + 1}`;
    select.append(option);
  });
  const exists = [...select.options].some((option) => option.value === current);
  select.value = exists ? current : "";
}

export async function refreshVoiceDevices(inputSelect: HTMLSelectElement | null, outputSelect: HTMLSelectElement | null, hint: HTMLElement | null) {
  if (!navigator.mediaDevices?.enumerateDevices) {
    if (hint) hint.textContent = "当前浏览器不支持枚举音频设备；仍会使用系统默认麦克风。";
    return;
  }
  try {
    const devices = await navigator.mediaDevices.enumerateDevices();
    const inputs = devices.filter((device) => device.kind === "audioinput");
    const outputs = devices.filter((device) => device.kind === "audiooutput");
    const selectableInputs = inputs.filter((device) => String(device.deviceId || "").trim());
    const selectableOutputs = outputs.filter((device) => String(device.deviceId || "").trim());
    const inputId = storedDeviceId(INPUT_DEVICE_KEY);
    const outputId = storedDeviceId(OUTPUT_DEVICE_KEY);
    fillDeviceSelect(inputSelect, inputs, "input", inputId);
    fillDeviceSelect(outputSelect, outputs, "output", outputId);
    if (hint) {
      const bluetooth = [...selectableInputs, ...selectableOutputs].filter((device) =>
        /bluetooth|蓝牙|hands.?free|headset|耳机/i.test(device.label || ""),
      ).length;
      if (selectableInputs.length) {
        hint.textContent = `已发现 ${selectableInputs.length} 个麦克风、${selectableOutputs.length} 个扬声器${bluetooth ? `，其中 ${bluetooth} 个像蓝牙设备` : ""}。蓝牙耳机在 Windows 配对后会自动出现在这里；朗读会走所选扬声器。`;
      } else if (selectableOutputs.length) {
        hint.textContent = `没有可用的麦克风；已发现 ${selectableOutputs.length} 个扬声器${bluetooth ? "（含蓝牙）" : ""}。朗读会走所选扬声器；要语音输入，请先在 Windows 配对麦克风或耳机。`;
      } else {
        hint.textContent =
          "浏览器没有返回可用的麦克风。蓝牙耳机请先在 Windows 设置 → 蓝牙和设备里配对，再点“刷新设备”；配对后麦克风和扬声器会出现在这里。";
      }
    }
  } catch (err: unknown) {
    if (hint) hint.textContent = `读取音频设备失败：${errorMessage(err)}`;
  }
}

export function selectedInputId(select: HTMLSelectElement | null) {
  return String(select?.value || storedDeviceId(INPUT_DEVICE_KEY) || "").trim();
}

export function selectedOutputId(select: HTMLSelectElement | null) {
  return String(select?.value || storedDeviceId(OUTPUT_DEVICE_KEY) || "").trim();
}

export async function applyOutputDevice(audio: HTMLAudioElement, outputSelect: HTMLSelectElement | null) {
  const outputId = String(outputSelect?.value || storedDeviceId(OUTPUT_DEVICE_KEY) || "").trim();
  if (!audio || !outputId || typeof audio.setSinkId !== "function") return;
  try {
    await audio.setSinkId(outputId);
  } catch (err: unknown) {
    toast(`无法切换到所选扬声器，继续用系统默认：${errorMessage(err)}`, true);
  }
}

