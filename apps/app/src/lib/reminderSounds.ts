import type { ReminderSoundPreset } from "./api";

export const REMINDER_SOUND_LABELS: Record<
  ReminderSoundPreset,
  { label: string; description: string }
> = {
  chime_soft: {
    label: "澄屿柔铃",
    description: "温和三音阶泛音，适合日常轻提醒",
  },
  bell_crisp: {
    label: "清脆风铃",
    description: "明亮清澈的钟声，穿透力适中",
  },
  marimba: {
    label: "木琴节拍",
    description: "轻快圆润的木质敲击旋律",
  },
  zen_bowl: {
    label: "静心颂钵",
    description: "舒缓绵长的低频共鸣泛音",
  },
  alarm_pulse: {
    label: "紧迫脉冲",
    description: "双脉冲强调提示音，适合强提醒",
  },
  custom: {
    label: "本地自定义音频",
    description: "离线播放你导入的本地音频文件",
  },
  silent: {
    label: "静音",
    description: "仅保留视觉提示，不发出声音",
  },
};

interface ToneNote {
  freq: number;
  endFreq?: number;
  startSec: number;
  durationSec: number;
  gain: number;
  type: OscillatorType;
  attackSec?: number;
}

const PRESET_NOTES: Record<
  Exclude<ReminderSoundPreset, "custom" | "silent">,
  ReadonlyArray<ToneNote>
> = {
  chime_soft: [
    { freq: 523.25, startSec: 0, durationSec: 0.45, gain: 0.32, type: "sine", attackSec: 0.015 },
    { freq: 659.25, startSec: 0.14, durationSec: 0.48, gain: 0.3, type: "sine", attackSec: 0.015 },
    { freq: 783.99, startSec: 0.28, durationSec: 0.62, gain: 0.28, type: "sine", attackSec: 0.02 },
  ],
  bell_crisp: [
    { freq: 880, startSec: 0, durationSec: 0.72, gain: 0.28, type: "sine", attackSec: 0.008 },
    { freq: 1318.51, startSec: 0.01, durationSec: 0.56, gain: 0.16, type: "sine", attackSec: 0.008 },
    { freq: 1760, startSec: 0.16, durationSec: 0.64, gain: 0.14, type: "triangle", attackSec: 0.008 },
  ],
  marimba: [
    { freq: 392.0, startSec: 0, durationSec: 0.22, gain: 0.34, type: "triangle", attackSec: 0.006 },
    { freq: 493.88, startSec: 0.11, durationSec: 0.22, gain: 0.32, type: "triangle", attackSec: 0.006 },
    { freq: 587.33, startSec: 0.22, durationSec: 0.24, gain: 0.34, type: "triangle", attackSec: 0.006 },
    { freq: 783.99, startSec: 0.34, durationSec: 0.36, gain: 0.3, type: "triangle", attackSec: 0.006 },
  ],
  zen_bowl: [
    { freq: 293.66, startSec: 0, durationSec: 1.65, gain: 0.32, type: "sine", attackSec: 0.045 },
    { freq: 295.8, startSec: 0, durationSec: 1.65, gain: 0.16, type: "sine", attackSec: 0.05 },
    { freq: 587.33, startSec: 0.04, durationSec: 1.25, gain: 0.12, type: "sine", attackSec: 0.04 },
  ],
  alarm_pulse: [
    { freq: 880, endFreq: 1046.5, startSec: 0, durationSec: 0.18, gain: 0.36, type: "triangle", attackSec: 0.008 },
    { freq: 1174.66, startSec: 0.2, durationSec: 0.22, gain: 0.34, type: "triangle", attackSec: 0.008 },
    { freq: 880, endFreq: 1046.5, startSec: 0.52, durationSec: 0.18, gain: 0.36, type: "triangle", attackSec: 0.008 },
    { freq: 1174.66, startSec: 0.72, durationSec: 0.28, gain: 0.34, type: "triangle", attackSec: 0.008 },
  ],
};

function clampVolume(volume: number): number {
  if (!Number.isFinite(volume)) return 0;
  return Math.min(1, Math.max(0, volume));
}

function getAudioContextCtor(): (new () => AudioContext) | null {
  if (typeof window === "undefined") return null;
  const win = window as unknown as {
    AudioContext?: new () => AudioContext;
    webkitAudioContext?: new () => AudioContext;
  };
  return win.AudioContext ?? win.webkitAudioContext ?? null;
}

export function playReminderSound(
  preset: ReminderSoundPreset,
  volume: number,
  customDataUrl?: string | null,
): () => void {
  const clampedVol = clampVolume(volume);
  if (preset === "silent" || clampedVol <= 0.001) {
    return () => {};
  }

  const trimmedCustomUrl = customDataUrl?.trim();
  if (preset === "custom" && trimmedCustomUrl) {
    if (typeof Audio !== "function") {
      return () => {};
    }
    try {
      const audio = new Audio(trimmedCustomUrl);
      audio.volume = clampedVol;
      const playResult = audio.play();
      if (playResult && typeof playResult.catch === "function") {
        void playResult.catch(() => {});
      }
      let stopped = false;
      return () => {
        if (stopped) return;
        stopped = true;
        try {
          audio.pause();
          audio.currentTime = 0;
        } catch {
          // Ignore teardown errors on mocked/detached audio elements.
        }
      };
    } catch {
      return () => {};
    }
  }

  const synthKey: Exclude<ReminderSoundPreset, "custom" | "silent"> =
    preset === "custom" ? "chime_soft" : preset;
  const AudioContextCtor = getAudioContextCtor();
  if (!AudioContextCtor) {
    return () => {};
  }

  let ctx: AudioContext | null = null;
  try {
    ctx = new AudioContextCtor();
    if (ctx.state === "suspended" && typeof ctx.resume === "function") {
      void ctx.resume().catch(() => {});
    }

    const masterGain = ctx.createGain();
    const now = ctx.currentTime;
    masterGain.gain.setValueAtTime(clampedVol, now);
    masterGain.connect(ctx.destination);

    const oscillators: OscillatorNode[] = [];
    const notes = PRESET_NOTES[synthKey];
    let maxEndSec = 0;

    for (const note of notes) {
      const osc = ctx.createOscillator();
      const noteGain = ctx.createGain();
      const startAt = now + note.startSec;
      const attackAt = startAt + (note.attackSec ?? 0.01);
      const endAt = startAt + note.durationSec;

      osc.type = note.type;
      osc.frequency.setValueAtTime(note.freq, startAt);
      if (note.endFreq !== undefined) {
        osc.frequency.exponentialRampToValueAtTime(note.endFreq, endAt);
      }

      noteGain.gain.setValueAtTime(0.0001, startAt);
      noteGain.gain.linearRampToValueAtTime(note.gain, attackAt);
      noteGain.gain.exponentialRampToValueAtTime(0.0001, endAt);

      osc.connect(noteGain);
      noteGain.connect(masterGain);
      osc.start(startAt);
      osc.stop(endAt + 0.02);

      oscillators.push(osc);
      if (note.startSec + note.durationSec > maxEndSec) {
        maxEndSec = note.startSec + note.durationSec;
      }
    }

    let stopped = false;
    let closeTimer: ReturnType<typeof setTimeout> | null = null;

    const stop = () => {
      if (stopped) return;
      stopped = true;
      if (closeTimer !== null) {
        clearTimeout(closeTimer);
        closeTimer = null;
      }
      for (const osc of oscillators) {
        try {
          osc.stop();
        } catch {
          // Oscillator may already have stopped.
        }
        try {
          osc.disconnect();
        } catch {
          // Ignore disconnect errors.
        }
      }
      try {
        masterGain.disconnect();
      } catch {
        // Ignore disconnect errors.
      }
      if (ctx && typeof ctx.close === "function") {
        void ctx.close().catch(() => {});
      }
    };

    closeTimer = setTimeout(stop, Math.round(maxEndSec * 1000) + 180);
    return stop;
  } catch {
    if (ctx && typeof ctx.close === "function") {
      void ctx.close().catch(() => {});
    }
    return () => {};
  }
}
