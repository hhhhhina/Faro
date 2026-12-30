import { useEffect } from "react";
import { AnimatePresence, motion } from "motion/react";
import { Flame, Gift, PackageOpen, ShieldCheck, Sparkles, Zap } from "lucide-react";
import type { LootRarity } from "../lib/api";
import { useEconomyStore } from "../stores/economyStore";
import { SPRING_BOUNCY, TieredLootBurst } from "./MotionPrimitives";

function playLootChime(rarity: LootRarity): void {
  if (typeof window === "undefined") return;
  const w = window as unknown as {
    AudioContext?: typeof AudioContext;
    webkitAudioContext?: typeof AudioContext;
  };
  const Ctor = w.AudioContext ?? w.webkitAudioContext;
  if (!Ctor) return;
  try {
    const ctx = new Ctor();
    const now = ctx.currentTime;
    const notes =
      rarity === "epic"
        ? [523.25, 659.25, 783.99, 1046.5]
        : rarity === "rare"
          ? [587.33, 880, 1174.66]
          : [659.25, 987.77];
    const peakGain = rarity === "epic" ? 0.09 : rarity === "rare" ? 0.075 : 0.055;
    notes.forEach((freq, idx) => {
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      const startAt = now + idx * 0.065;
      osc.type = rarity === "epic" ? "triangle" : "sine";
      osc.frequency.setValueAtTime(freq, startAt);
      gain.gain.setValueAtTime(0.0001, startAt);
      gain.gain.exponentialRampToValueAtTime(peakGain, startAt + 0.02);
      gain.gain.exponentialRampToValueAtTime(0.0001, startAt + 0.34);
      osc.connect(gain);
      gain.connect(ctx.destination);
      osc.start(startAt);
      osc.stop(startAt + 0.38);
    });
    window.setTimeout(() => {
      void ctx.close().catch(() => {});
    }, 850);
  } catch {
    // WebAudio unavailable or blocked by user-gesture policy.
  }
}

export function LootFeedbackOverlay() {
  const lastLoot = useEconomyStore((s) => s.lastLoot);
  const soundEnabled = useEconomyStore((s) => s.soundEnabled);
  const clearLastLoot = useEconomyStore((s) => s.clearLastLoot);

  useEffect(() => {
    if (!lastLoot) return;
    if (soundEnabled) {
      playLootChime(lastLoot.rarity);
    }
    const timer = window.setTimeout(() => {
      clearLastLoot();
    }, 2400);
    return () => window.clearTimeout(timer);
  }, [lastLoot?.seq, soundEnabled, clearLastLoot]);

  const rarity: LootRarity = lastLoot?.rarity ?? "common";

  const pillBorder =
    rarity === "epic"
      ? "rgba(192, 132, 252, 0.72)"
      : rarity === "rare"
        ? "rgba(245, 158, 11, 0.65)"
        : "var(--glass-border-rim)";

  const pillAccentColor =
    rarity === "epic"
      ? "#a855f7"
      : rarity === "rare"
        ? "#d97706"
        : "var(--accent)";

  const badgeText = (() => {
    if (!lastLoot) return "";
    if (lastLoot.eventKind === "wish_redeem") return "心愿兑现达成";
    if (lastLoot.eventKind === "ice_start") return "破盾起步奖";
    if (rarity === "epic") return "史诗大爆 +80%";
    if (rarity === "rare") return "暴击 +30%";
    return "任务入账";
  })();

  const comboLabel =
    lastLoot && lastLoot.combo_count >= 3
      ? "Combo ×1.2"
      : lastLoot && lastLoot.combo_count === 2
        ? "Combo ×1.1"
        : null;

  return (
    <div
      className="pointer-events-none fixed inset-x-0 top-4 z-[90] flex justify-center px-4"
      aria-live="polite"
    >
      <AnimatePresence>
        {lastLoot && (
          <motion.button
            key={lastLoot.seq}
            type="button"
            data-testid="loot-feedback-overlay"
            data-rarity={rarity}
            onClick={clearLastLoot}
            initial={{ opacity: 0, y: -16, scale: 0.9 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: -12, scale: 0.94, transition: { duration: 0.18 } }}
            transition={SPRING_BOUNCY}
            className="liquid-pill pointer-events-auto relative flex max-w-md flex-col items-center gap-1 px-4 py-2.5 text-left"
            style={{
              borderColor: pillBorder,
              boxShadow:
                rarity === "epic"
                  ? "0 14px 36px -8px rgba(168, 85, 247, 0.35), var(--shadow-elevated)"
                  : rarity === "rare"
                    ? "0 14px 32px -8px rgba(245, 158, 11, 0.3), var(--shadow-elevated)"
                    : "var(--shadow-elevated)",
            }}
          >
            <TieredLootBurst burstKey={lastLoot.seq} rarity={rarity} />

            <div className="relative z-10 flex flex-wrap items-center justify-center gap-2">
              <span
                className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-bold text-white"
                style={{
                  background:
                    rarity === "epic"
                      ? "linear-gradient(135deg, #a855f7, #ec4899, #f59e0b)"
                      : rarity === "rare"
                        ? "linear-gradient(135deg, #f59e0b, #ea580c)"
                        : "var(--accent)",
                }}
              >
                {lastLoot.eventKind === "wish_redeem" ? (
                  <Gift size={11} />
                ) : lastLoot.eventKind === "ice_start" ? (
                  <ShieldCheck size={11} />
                ) : rarity === "epic" ? (
                  <Sparkles size={11} />
                ) : (
                  <Zap size={11} />
                )}
                {badgeText}
              </span>

              {lastLoot.eventKind === "wish_redeem" ? (
                <span
                  className="text-xs font-semibold"
                  style={{ color: "var(--text-primary)" }}
                >
                  已兑现「{lastLoot.wishTitle}」
                </span>
              ) : (
                <span
                  className="text-sm font-bold tabular-nums"
                  style={{ color: pillAccentColor }}
                >
                  +{lastLoot.spend_awarded} 积分
                </span>
              )}

              {lastLoot.dream_awarded > 0 && (
                <span
                  className="rounded-full px-2 py-0.5 text-[11px] font-semibold tabular-nums"
                  style={{
                    backgroundColor: "rgba(168, 85, 247, 0.14)",
                    color: "#a855f7",
                  }}
                >
                  +{lastLoot.dream_awarded} 梦想值
                </span>
              )}

              {comboLabel && lastLoot.eventKind !== "wish_redeem" && (
                <span
                  className="inline-flex items-center gap-0.5 rounded-full px-2 py-0.5 text-[11px] font-semibold"
                  style={{
                    backgroundColor: "rgba(245, 158, 11, 0.14)",
                    color: "#d97706",
                  }}
                >
                  <Flame size={10} />
                  {comboLabel}
                </span>
              )}
            </div>

            {lastLoot.released_from_bag > 0 && (
              <div
                className="relative z-10 inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-[11px] font-semibold"
                style={{
                  backgroundColor: "rgba(16, 185, 129, 0.14)",
                  color: "#059669",
                }}
              >
                <PackageOpen size={11} />
                战利品袋已释放 +{lastLoot.released_from_bag}
              </div>
            )}

            {(lastLoot.held_in_bag > 0 || lastLoot.wip_overloaded) && (
              <p
                className="relative z-10 text-[11px]"
                style={{ color: "#d97706" }}
              >
                {lastLoot.held_in_bag > 0
                  ? `精力分散 · +${lastLoot.held_in_bag} 暂存战利品袋（收尾 1 个旧坑即全额释放）`
                  : "精力分散 · 同时进行中破冰任务较多，收尾 1 项可解除软护栏"}
              </p>
            )}
          </motion.button>
        )}
      </AnimatePresence>
    </div>
  );
}
