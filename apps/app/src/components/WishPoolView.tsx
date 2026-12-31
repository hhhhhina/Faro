import { useEffect, useMemo, useState, type FormEvent } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Coins,
  ExternalLink,
  Flame,
  Gift,
  History,
  Lock,
  Package,
  Plus,
  Sparkles,
  Trash2,
  Trophy,
  Volume2,
  VolumeX,
  X,
} from "lucide-react";
import type { LootRarity, Wish, WishTier } from "../lib/api";
import { useAppStore } from "../stores/appStore";
import { useEconomyStore } from "../stores/economyStore";
import { SPRING_SNAPPY, SmoothCollapse } from "./MotionPrimitives";

const TIER_META: Record<
  WishTier,
  {
    label: string;
    subtitle: string;
    defaultCost: number;
    accent: string;
    softBg: string;
  }
> = {
  t1: {
    label: "T1 日常小奖",
    subtitle: "即时回血 · 扣消费池不扣梦想值",
    defaultCost: 30,
    accent: "#10b981",
    softBg: "rgba(16, 185, 129, 0.12)",
  },
  t2: {
    label: "T2 阶段犒劳",
    subtitle: "周末奖励 · 扣消费池不扣梦想值",
    defaultCost: 120,
    accent: "#f59e0b",
    softBg: "rgba(245, 158, 11, 0.13)",
  },
  t3: {
    label: "T3 终极梦想",
    subtitle: "锁定灯塔 · 每次行动自动镜像充能",
    defaultCost: 500,
    accent: "#8b5cf6",
    softBg: "rgba(139, 92, 246, 0.14)",
  },
};

const LEDGER_KIND_LABEL: Record<string, string> = {
  ice_start: "破冰起步",
  loot_release: "战利品释放",
  task_finish: "任务完工",
  crit_bonus: "暴击加成",
  wish_redeem: "心愿兑现",
  manual_adjust: "手动调整",
};

const RARITY_LABEL: Record<LootRarity, { text: string; color: string; bg: string }> = {
  common: { text: "普通", color: "var(--text-secondary)", bg: "var(--bg-hover)" },
  rare: { text: "精良", color: "#d97706", bg: "rgba(245, 158, 11, 0.15)" },
  epic: { text: "史诗", color: "#9333ea", bg: "rgba(168, 85, 247, 0.16)" },
};

function formatLedgerTime(ms: number): string {
  const dt = new Date(ms);
  const mm = String(dt.getMonth() + 1).padStart(2, "0");
  const dd = String(dt.getDate()).padStart(2, "0");
  const hh = String(dt.getHours()).padStart(2, "0");
  const min = String(dt.getMinutes()).padStart(2, "0");
  return `${mm}-${dd} ${hh}:${min}`;
}

export function WishPoolView() {
  const todayDate = useAppStore((s) => s.todayDate);
  const summary = useEconomyStore((s) => s.summary);
  const wishes = useEconomyStore((s) => s.wishes);
  const ledger = useEconomyStore((s) => s.ledger);
  const soundEnabled = useEconomyStore((s) => s.soundEnabled);
  const shimmerSeq = useEconomyStore((s) => s.shimmerSeq);
  const loading = useEconomyStore((s) => s.loading);
  const error = useEconomyStore((s) => s.error);
  const refreshSummary = useEconomyStore((s) => s.refreshSummary);
  const refreshWishes = useEconomyStore((s) => s.refreshWishes);
  const refreshLedger = useEconomyStore((s) => s.refreshLedger);
  const createWish = useEconomyStore((s) => s.createWish);
  const deleteWish = useEconomyStore((s) => s.deleteWish);
  const lockT3 = useEconomyStore((s) => s.lockT3);
  const redeemWish = useEconomyStore((s) => s.redeemWish);
  const setSoundEnabled = useEconomyStore((s) => s.setSoundEnabled);
  const clearError = useEconomyStore((s) => s.clearError);

  const [tierDraft, setTierDraft] = useState<WishTier>("t1");
  const [titleDraft, setTitleDraft] = useState("");
  const [costDraft, setCostDraft] = useState("30");
  const [urlDraft, setUrlDraft] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const [busyWishId, setBusyWishId] = useState<string | null>(null);
  const [ledgerOpen, setLedgerOpen] = useState(false);
  const [shimmering, setShimmering] = useState(false);

  useEffect(() => {
    void refreshSummary(todayDate);
    void refreshWishes(false);
  }, [todayDate, refreshSummary, refreshWishes]);

  useEffect(() => {
    if (shimmerSeq <= 0) return;
    setShimmering(true);
    const timer = window.setTimeout(() => setShimmering(false), 680);
    return () => window.clearTimeout(timer);
  }, [shimmerSeq]);

  const wishesByTier = useMemo(() => {
    const grouped: Record<WishTier, Wish[]> = { t1: [], t2: [], t3: [] };
    for (const wish of wishes) {
      if (wish.deleted_at !== null || wish.status === "archived") continue;
      grouped[wish.tier].push(wish);
    }
    return grouped;
  }, [wishes]);

  const spendBalance = summary?.spend_balance ?? 0;
  const dreamBalance = summary?.dream_balance ?? 0;
  const pendingHold = summary?.pending_hold_balance ?? 0;
  const wipOverloaded = summary?.wip_overloaded ?? false;
  const wipOpenCount = summary?.wip_open_count ?? 0;
  const comboCount = summary?.today_combo_count ?? 0;
  const lockedT3 = summary?.locked_t3_wish ?? null;
  const t3Pct = Math.min(100, Math.max(0, summary?.t3_progress_pct ?? 0));

  const comboBadge =
    comboCount >= 3
      ? `Combo ×1.2 · 今日连击 ${comboCount}`
      : comboCount === 2
        ? "Combo ×1.1 · 今日连击 2"
        : `今日已收尾 ${comboCount} 项`;

  async function handleCreateWish(e: FormEvent) {
    e.preventDefault();
    const trimmed = titleDraft.trim();
    const parsedCost = Math.max(1, Math.round(Number(costDraft) || 0));
    if (!trimmed || parsedCost <= 0 || submitting) return;
    setSubmitting(true);
    try {
      await createWish({
        tier: tierDraft,
        title: trimmed,
        cost: parsedCost,
        action_url: urlDraft.trim() || null,
      });
      setTitleDraft("");
      setUrlDraft("");
      setCostDraft(String(TIER_META[tierDraft].defaultCost));
    } catch {
      // Store error surfaced in banner.
    } finally {
      setSubmitting(false);
    }
  }

  async function handleLockT3(id: string) {
    setBusyWishId(id);
    try {
      await lockT3(id, todayDate);
    } catch {
      // Handled in store.
    } finally {
      setBusyWishId(null);
    }
  }

  async function handleRedeem(id: string) {
    setBusyWishId(id);
    try {
      await redeemWish(id, todayDate);
      if (ledgerOpen) {
        void refreshLedger(30);
      }
    } catch {
      // Handled in store.
    } finally {
      setBusyWishId(null);
    }
  }

  async function handleDelete(id: string) {
    setBusyWishId(id);
    try {
      await deleteWish(id);
    } catch {
      // Handled in store.
    } finally {
      setBusyWishId(null);
    }
  }

  function handleToggleLedger() {
    const next = !ledgerOpen;
    setLedgerOpen(next);
    if (next) {
      void refreshLedger(30);
    }
  }

  return (
    <section
      data-testid="wish-pool-view"
      className="custom-scrollbar flex h-full min-w-0 flex-1 flex-col gap-4 overflow-y-auto"
      style={{ padding: "var(--density-pad)" }}
    >
      {/* Header */}
      <header className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h1
            className="flex items-center gap-2 text-xl font-bold tracking-tight"
            style={{ color: "var(--text-primary)" }}
          >
            <Gift size={20} style={{ color: "var(--accent)" }} />
            心愿池
          </h1>
          <p className="text-xs" style={{ color: "var(--text-secondary)" }}>
            消费池与梦想值双轨并行 · 兑现日常小奖绝不扣减 T3 终极梦想进度
          </p>
        </div>

        <button
          type="button"
          aria-label={soundEnabled ? "关闭战利品音效" : "开启战利品音效"}
          onClick={() => setSoundEnabled(!soundEnabled)}
          className="faro-transition cloudy-press liquid-glass inline-flex items-center gap-1.5 rounded-full px-3 py-1.5 text-xs font-medium"
          style={{
            color: soundEnabled ? "var(--accent)" : "var(--text-tertiary)",
          }}
        >
          {soundEnabled ? <Volume2 size={14} /> : <VolumeX size={14} />}
          <span>{soundEnabled ? "战利品音效：开" : "战利品音效：静音"}</span>
        </button>
      </header>

      {error && (
        <div
          role="alert"
          className="flex items-center justify-between gap-2 rounded-xl border px-3 py-2 text-xs"
          style={{
            borderColor: "rgba(239, 68, 68, 0.35)",
            backgroundColor: "rgba(239, 68, 68, 0.12)",
            color: "#ef4444",
          }}
        >
          <span>{error}</span>
          <button
            type="button"
            aria-label="关闭心愿池错误提示"
            onClick={clearError}
            className="rounded p-0.5 hover:bg-black/10"
          >
            <X size={13} />
          </button>
        </div>
      )}

      {/* Top Hero Liquid-Glass Card */}
      <div
        data-testid="wish-hero-card"
        className={`glass-card relative p-4 sm:p-5 ${shimmering ? "wish-charge-shimmer" : ""}`}
      >
        <div className="grid grid-cols-1 gap-4 md:grid-cols-12 md:items-center">
          {/* Spend Pool Balance */}
          <div className="md:col-span-4">
            <p
              className="flex items-center gap-1.5 text-xs font-medium"
              style={{ color: "var(--text-secondary)" }}
            >
              <Coins size={14} style={{ color: "var(--accent)" }} />
              自由消费池余额
            </p>
            <div className="mt-1 flex items-baseline gap-1.5">
              <span
                data-testid="spend-balance-value"
                className="text-3xl font-extrabold tracking-tight tabular-nums"
                style={{ color: "var(--text-primary)" }}
              >
                {spendBalance}
              </span>
              <span className="text-xs font-medium" style={{ color: "var(--text-tertiary)" }}>
                分（可随时兑现 T1/T2）
              </span>
            </div>
          </div>

          {/* T3 Dream Lighthouse Progress */}
          <div
            className="rounded-2xl p-3.5 md:col-span-8"
            style={{
              backgroundColor: "var(--bg-hover)",
              border: "1px solid var(--border-subtle)",
            }}
          >
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex min-w-0 items-center gap-2">
                <span
                  className="flex h-7 w-7 shrink-0 items-center justify-center rounded-xl"
                  style={{
                    backgroundColor: "rgba(139, 92, 246, 0.16)",
                    color: "#8b5cf6",
                  }}
                >
                  <Trophy size={14} />
                </span>
                <div className="min-w-0">
                  <p
                    className="text-[11px] font-medium"
                    style={{ color: "var(--text-tertiary)" }}
                  >
                    T3 梦想灯塔（镜像充能）
                  </p>
                  <p
                    data-testid="locked-t3-title"
                    className="truncate text-sm font-semibold"
                    style={{ color: "var(--text-primary)" }}
                  >
                    {lockedT3 ? lockedT3.title : "尚未锁定 T3 终极梦想"}
                  </p>
                </div>
              </div>

              <div className="flex items-center gap-2">
                <span
                  data-testid="t3-progress-label"
                  className="text-xs font-bold tabular-nums"
                  style={{ color: "#8b5cf6" }}
                >
                  {lockedT3 ? `${dreamBalance} / ${lockedT3.cost} · ${t3Pct}%` : `累计梦想值 ${dreamBalance}`}
                </span>
                {lockedT3 && dreamBalance >= lockedT3.cost && (
                  <button
                    type="button"
                    disabled={busyWishId === lockedT3.id}
                    onClick={() => void handleRedeem(lockedT3.id)}
                    className="faro-transition cloudy-press inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-xs font-semibold text-white disabled:opacity-40"
                    style={{
                      background: "linear-gradient(135deg, #8b5cf6, #ec4899)",
                    }}
                  >
                    <Sparkles size={12} />
                    兑现梦想
                  </button>
                )}
              </div>
            </div>

            <div
              role="progressbar"
              aria-label="T3 梦想灯塔进度"
              aria-valuenow={t3Pct}
              aria-valuemin={0}
              aria-valuemax={100}
              className="mt-2.5 h-2.5 w-full overflow-hidden rounded-full"
              style={{ backgroundColor: "var(--border-subtle)" }}
            >
              <div
                data-testid="t3-progress-bar-fill"
                className="h-full rounded-full transition-all duration-300"
                style={{
                  width: `${t3Pct}%`,
                  background: "linear-gradient(90deg, var(--accent), #8b5cf6, #ec4899)",
                }}
              />
            </div>
          </div>
        </div>

        {/* Status pills: Combo Aura + Loot Bag + WIP Soft Guardrail */}
        <div className="mt-3.5 flex flex-wrap items-center gap-2">
          <span
            data-testid="combo-aura-pill"
            className="inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-xs font-semibold"
            style={{
              backgroundColor:
                comboCount >= 2 ? "rgba(245, 158, 11, 0.15)" : "var(--bg-hover)",
              color: comboCount >= 2 ? "#d97706" : "var(--text-secondary)",
            }}
          >
            <Flame size={12} />
            {comboBadge}
          </span>

          {pendingHold > 0 && (
            <span
              data-testid="pending-loot-bag-pill"
              className="inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-xs font-semibold"
              style={{
                backgroundColor: "rgba(245, 158, 11, 0.16)",
                color: "#d97706",
              }}
            >
              <Package size={12} />
              待解锁战利品袋 +{pendingHold}（收尾 1 个破冰中任务即全额释放）
            </span>
          )}

          {wipOverloaded && (
            <span
              data-testid="wip-overload-pill"
              className="inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-xs font-medium"
              style={{
                backgroundColor: "rgba(244, 63, 94, 0.12)",
                color: "#e11d48",
              }}
            >
              精力分散 · 当前 {wipOpenCount} 个破冰进行中（起步奖半额暂存袋中）
            </span>
          )}
        </div>
      </div>

      {/* Inline Create Wish Form */}
      <form
        onSubmit={(e) => void handleCreateWish(e)}
        data-testid="create-wish-form"
        className="glass-surface flex flex-wrap items-center gap-2 rounded-2xl p-3"
      >
        <select
          aria-label="心愿档位"
          value={tierDraft}
          onChange={(e) => {
            const nextTier = e.target.value as WishTier;
            setTierDraft(nextTier);
            setCostDraft(String(TIER_META[nextTier].defaultCost));
          }}
          className="control-surface px-2.5 py-1.5 text-xs font-medium"
        >
          <option value="t1">T1 日常小奖</option>
          <option value="t2">T2 阶段犒劳</option>
          <option value="t3">T3 终极梦想</option>
        </select>

        <input
          type="text"
          aria-label="心愿名称"
          value={titleDraft}
          onChange={(e) => setTitleDraft(e.target.value)}
          placeholder="输入新心愿，例如：一杯手冲咖啡 / 新机械键盘..."
          className="control-surface min-w-[160px] flex-1 px-3 py-1.5 text-xs"
        />

        <div className="flex items-center gap-1">
          <input
            type="number"
            aria-label="心愿定价"
            min={1}
            max={999999}
            value={costDraft}
            onChange={(e) => setCostDraft(e.target.value)}
            className="control-surface w-20 px-2.5 py-1.5 text-xs tabular-nums"
          />
          <span className="text-xs" style={{ color: "var(--text-tertiary)" }}>
            分
          </span>
        </div>

        <input
          type="url"
          aria-label="心愿链接"
          value={urlDraft}
          onChange={(e) => setUrlDraft(e.target.value)}
          placeholder="可选链接（https://...）"
          className="control-surface w-44 px-2.5 py-1.5 text-xs"
        />

        <button
          type="submit"
          disabled={submitting || !titleDraft.trim()}
          className="faro-transition cloudy-press inline-flex items-center gap-1 rounded-xl px-3 py-1.5 text-xs font-semibold text-white disabled:opacity-40"
          style={{ backgroundColor: "var(--accent)" }}
        >
          <Plus size={13} />
          添加心愿
        </button>
      </form>

      {/* Three Tier Columns */}
      <div className="grid grid-cols-1 gap-3.5 lg:grid-cols-3">
        {(["t1", "t2", "t3"] as const).map((tier) => {
          const meta = TIER_META[tier];
          const list = wishesByTier[tier];
          return (
            <div
              key={tier}
              data-testid={`wish-tier-${tier}`}
              className="glass-surface flex flex-col gap-2.5 rounded-2xl p-3.5"
            >
              <div className="flex items-center justify-between gap-2">
                <div>
                  <h2
                    className="text-sm font-bold"
                    style={{ color: meta.accent }}
                  >
                    {meta.label}
                  </h2>
                  <p className="text-[11px]" style={{ color: "var(--text-tertiary)" }}>
                    {meta.subtitle}
                  </p>
                </div>
                <span
                  className="rounded-full px-2 py-0.5 text-[11px] font-semibold tabular-nums"
                  style={{ backgroundColor: meta.softBg, color: meta.accent }}
                >
                  {list.length}
                </span>
              </div>

              {loading && list.length === 0 ? (
                <p className="py-4 text-center text-xs" style={{ color: "var(--text-tertiary)" }}>
                  加载中...
                </p>
              ) : list.length === 0 ? (
                <div
                  className="rounded-xl border border-dashed px-3 py-5 text-center text-xs"
                  style={{
                    borderColor: "var(--border-subtle)",
                    color: "var(--text-tertiary)",
                  }}
                >
                  暂无{meta.label}，可在上方自由定价添加
                </div>
              ) : (
                <div className="space-y-2">
                  <AnimatePresence initial={false}>
                    {list.map((wish) => {
                      const isLocked = wish.status === "locked_t3";
                      const isRedeemed = wish.status === "redeemed";
                      const available = tier === "t3" ? dreamBalance : spendBalance;
                      const canAfford = available >= wish.cost;
                      const isBusy = busyWishId === wish.id;
                      return (
                        <motion.div
                          key={wish.id}
                          layout="position"
                          initial={{ opacity: 0, y: 5 }}
                          animate={{ opacity: 1, y: 0 }}
                          exit={{ opacity: 0, scale: 0.96 }}
                          transition={SPRING_SNAPPY}
                          data-testid={`wish-card-${wish.id}`}
                          className="liquid-glass rounded-xl p-3"
                          style={{
                            borderColor: isLocked
                              ? "#8b5cf6"
                              : "var(--glass-border-rim)",
                          }}
                        >
                          <div className="flex items-start justify-between gap-2">
                            <div className="min-w-0 flex-1">
                              <div className="flex flex-wrap items-center gap-1.5">
                                <span
                                  className={`faro-content-text font-semibold ${
                                    isRedeemed ? "line-through opacity-60" : ""
                                  }`}
                                  style={{ color: "var(--text-primary)" }}
                                >
                                  {wish.title}
                                </span>
                                {isLocked && (
                                  <span
                                    className="inline-flex items-center gap-0.5 rounded-full px-1.5 py-0.5 text-[10px] font-semibold"
                                    style={{
                                      backgroundColor: "rgba(139, 92, 246, 0.16)",
                                      color: "#8b5cf6",
                                    }}
                                  >
                                    <Lock size={9} />
                                    已锁定灯塔
                                  </span>
                                )}
                                {isRedeemed && (
                                  <span
                                    className="inline-flex items-center gap-0.5 rounded-full px-1.5 py-0.5 text-[10px] font-semibold"
                                    style={{
                                      backgroundColor: "rgba(16, 185, 129, 0.15)",
                                      color: "#059669",
                                    }}
                                  >
                                    <CheckCircle2 size={9} />
                                    已兑现
                                  </span>
                                )}
                              </div>

                              <div className="mt-1 flex items-center gap-2 text-xs">
                                <span
                                  className="font-bold tabular-nums"
                                  style={{ color: meta.accent }}
                                >
                                  {wish.cost} 分
                                </span>
                                {wish.action_url && (
                                  <a
                                    href={wish.action_url}
                                    target="_blank"
                                    rel="noreferrer"
                                    className="inline-flex items-center gap-0.5 text-[11px] underline opacity-80 hover:opacity-100"
                                    style={{ color: "var(--accent)" }}
                                  >
                                    <ExternalLink size={10} />
                                    直达链接
                                  </a>
                                )}
                              </div>
                            </div>

                            <button
                              type="button"
                              aria-label={`删除心愿 ${wish.title}`}
                              disabled={isBusy}
                              onClick={() => void handleDelete(wish.id)}
                              className="faro-transition flex h-6 w-6 shrink-0 items-center justify-center rounded-lg hover:bg-rose-500/10 hover:text-rose-500"
                              style={{ color: "var(--text-tertiary)" }}
                            >
                              <Trash2 size={12} />
                            </button>
                          </div>

                          {!isRedeemed && (
                            <div className="mt-2.5 flex flex-wrap items-center gap-1.5">
                              {tier === "t3" && !isLocked && (
                                <button
                                  type="button"
                                  disabled={isBusy}
                                  onClick={() => void handleLockT3(wish.id)}
                                  className="faro-transition cloudy-press inline-flex items-center gap-1 rounded-lg border px-2 py-1 text-[11px] font-medium hover:brightness-95 disabled:opacity-40"
                                  style={{
                                    borderColor: "rgba(139, 92, 246, 0.4)",
                                    backgroundColor: "rgba(139, 92, 246, 0.1)",
                                    color: "#8b5cf6",
                                  }}
                                >
                                  <Lock size={10} />
                                  锁定为当前 T3 梦想
                                </button>
                              )}

                              <button
                                type="button"
                                disabled={isBusy || !canAfford}
                                title={
                                  canAfford
                                    ? "立即兑现此心愿"
                                    : tier === "t3"
                                      ? `梦想值还差 ${wish.cost - available} 分`
                                      : `消费池还差 ${wish.cost - available} 分`
                                }
                                onClick={() => void handleRedeem(wish.id)}
                                className="faro-transition cloudy-press ml-auto inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-semibold text-white disabled:opacity-40"
                                style={{ backgroundColor: meta.accent }}
                              >
                                <Sparkles size={10} />
                                {canAfford
                                  ? "兑现心愿"
                                  : `差 ${Math.max(1, wish.cost - available)} 分`}
                              </button>
                            </div>
                          )}
                        </motion.div>
                      );
                    })}
                  </AnimatePresence>
                </div>
              )}
            </div>
          );
        })}
      </div>

      {/* Collapsible Reward Ledger */}
      <div className="glass-surface rounded-2xl p-3.5">
        <button
          type="button"
          onClick={handleToggleLedger}
          aria-expanded={ledgerOpen}
          className="flex w-full items-center justify-between gap-2 text-left text-xs font-semibold"
          style={{ color: "var(--text-primary)" }}
        >
          <span className="flex items-center gap-1.5">
            {ledgerOpen ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
            <History size={13} style={{ color: "var(--accent)" }} />
            近期战利品账本（reward_ledger）
          </span>
          <span className="text-[11px] font-normal" style={{ color: "var(--text-tertiary)" }}>
            Append-Only 多端合并无覆盖
          </span>
        </button>

        <SmoothCollapse open={ledgerOpen}>
          <div className="mt-3 space-y-1.5">
            {ledger.length === 0 ? (
              <p className="py-3 text-center text-xs" style={{ color: "var(--text-tertiary)" }}>
                暂无积分流水，完成任务或 5 分钟破冰即可掉落积分
              </p>
            ) : (
              ledger.map((entry) => {
                const rarityBadge = RARITY_LABEL[entry.rarity] ?? RARITY_LABEL.common;
                return (
                  <div
                    key={entry.id}
                    className="flex flex-wrap items-center justify-between gap-2 rounded-xl px-3 py-2 text-xs"
                    style={{
                      backgroundColor: "var(--bg-hover)",
                      border: "1px solid var(--border-subtle)",
                    }}
                  >
                    <div className="flex min-w-0 items-center gap-2">
                      <span
                        className="rounded-full px-2 py-0.5 text-[10px] font-semibold"
                        style={{
                          backgroundColor: rarityBadge.bg,
                          color: rarityBadge.color,
                        }}
                      >
                        {rarityBadge.text}
                      </span>
                      <span className="font-medium" style={{ color: "var(--text-primary)" }}>
                        {LEDGER_KIND_LABEL[entry.kind] ?? entry.kind}
                      </span>
                      {entry.note && (
                        <span
                          className="truncate text-[11px]"
                          style={{ color: "var(--text-secondary)" }}
                        >
                          {entry.note}
                        </span>
                      )}
                    </div>

                    <div className="flex shrink-0 items-center gap-2 tabular-nums">
                      {entry.spend_delta !== 0 && (
                        <span
                          className="font-semibold"
                          style={{
                            color: entry.spend_delta > 0 ? "#10b981" : "#f43f5e",
                          }}
                        >
                          消费 {entry.spend_delta > 0 ? `+${entry.spend_delta}` : entry.spend_delta}
                        </span>
                      )}
                      {entry.dream_delta !== 0 && (
                        <span className="font-semibold" style={{ color: "#8b5cf6" }}>
                          梦想 {entry.dream_delta > 0 ? `+${entry.dream_delta}` : entry.dream_delta}
                        </span>
                      )}
                      {entry.pending_hold !== 0 && (
                        <span className="text-[11px]" style={{ color: "#d97706" }}>
                          袋 {entry.pending_hold > 0 ? `+${entry.pending_hold}` : entry.pending_hold}
                        </span>
                      )}
                      <span className="text-[10px]" style={{ color: "var(--text-tertiary)" }}>
                        {formatLedgerTime(entry.created_at)}
                      </span>
                    </div>
                  </div>
                );
              })
            )}
          </div>
        </SmoothCollapse>
      </div>
    </section>
  );
}
