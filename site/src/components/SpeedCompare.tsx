import { useEffect, useRef, useState } from 'react';
import { motion, useInView, useReducedMotion } from 'motion/react';
import { Cpu, RotateCcw } from 'lucide-react';
import {
  ARCHITECTURE_DIFF_ROWS,
  MEMORY_AXIS_ROWS,
  SPEED_KPIS,
} from '../data/oxidirData';
import { EASE_OUT_STRONG, REDUCED_INSTANT } from '../lib/motionTokens';

const KPI_DELAYS = [0, 0.055, 0.1, 0.135] as const;
const BAR_DELAYS = [0, 0.07, 0.12] as const;
const DIFF_DELAYS = [0, 0.05, 0.09, 0.12] as const;

const KPI_CELL_BORDERS = [
  'border-b border-white/[0.08] sm:border-r lg:border-b-0',
  'border-b border-white/[0.08] lg:border-b-0 lg:border-r',
  'border-b border-white/[0.08] sm:border-b-0 sm:border-r',
  '',
] as const;

interface KpiTarget {
  target: number;
  decimals: number;
  suffix: string;
}

const KPI_TARGETS: Record<string, KpiTarget> = {
  'ntfs-scan': { target: 116.88, decimals: 2, suffix: ' ms' },
  'warm-switch': { target: 0, decimals: 0, suffix: ' ms' },
  'idle-ram': { target: 36.29, decimals: 2, suffix: ' MiB' },
  'portable-exe': { target: 8.71, decimals: 2, suffix: ' MiB' },
};

function AnimatedKpiValue({
  id,
  fallback,
  activeRun,
  replayCount,
  reduceMotion,
}: {
  id: string;
  fallback: string;
  activeRun: boolean;
  replayCount: number;
  reduceMotion: boolean;
}) {
  const spec = KPI_TARGETS[id];
  const [display, setDisplay] = useState<string>(() =>
    reduceMotion || !spec
      ? fallback
      : spec.target === 0
        ? fallback
        : `${(0).toFixed(spec.decimals)}${spec.suffix}`,
  );

  useEffect(() => {
    if (!spec || reduceMotion || !activeRun) {
      setDisplay(fallback);
      return;
    }

    if (spec.target === 0) {
      setDisplay(fallback);
      return;
    }

    let rafId = 0;
    const start = performance.now();
    const duration = 650;

    const tick = (now: number) => {
      const progress = Math.min((now - start) / duration, 1);
      const eased = 1 - Math.pow(1 - progress, 3);
      const current = spec.target * eased;
      setDisplay(`${current.toFixed(spec.decimals)}${spec.suffix}`);

      if (progress < 1) {
        rafId = requestAnimationFrame(tick);
      } else {
        setDisplay(fallback);
      }
    };

    rafId = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(rafId);
  }, [activeRun, fallback, id, reduceMotion, replayCount, spec]);

  if (spec?.target === 0 && !reduceMotion && activeRun) {
    return (
      <motion.span
        key={`zero-${replayCount}`}
        initial={{ opacity: 0.75, scale: 0.94 }}
        animate={{ opacity: 1, scale: 1 }}
        transition={{ duration: 0.36, ease: EASE_OUT_STRONG }}
        className="inline-block origin-left"
      >
        {display}
      </motion.span>
    );
  }

  return <span>{display}</span>;
}

export function SpeedCompare() {
  const [replayCount, setReplayCount] = useState(0);
  const sectionRef = useRef<HTMLElement | null>(null);
  const isInView = useInView(sectionRef, { once: true, amount: 'some' });
  const reduceMotion = Boolean(useReducedMotion());

  const activeRun = reduceMotion || isInView || replayCount > 0;

  return (
    <section
      ref={sectionRef}
      id="speed"
      className="border-t border-white/[0.08] py-20 sm:py-24"
    >
      <div className="mx-auto max-w-5xl px-4 sm:px-6">
        {/* Section Header */}
        <div className="mb-10 max-w-2xl">
          <h2 className="text-2xl font-bold tracking-[-0.03em] text-[#F4F6FB] sm:text-4xl">
            8.71 MiB binary. 116.88 ms for 100k files.
          </h2>
          <p className="mt-2 text-sm text-[#9EA6B5]">
            Measured Windows 11 x64 release samples alongside typical Windows file manager runtime architectures.
          </p>
        </div>

        {/* Top — 4-KPI Hairline Strip */}
        <div className="grid grid-cols-1 border-y border-white/[0.08] sm:grid-cols-2 lg:grid-cols-4">
          {SPEED_KPIS.map((kpi, idx) => (
            <motion.div
              key={kpi.id}
              initial={reduceMotion ? { opacity: 0 } : { opacity: 0, y: 12 }}
              animate={
                activeRun
                  ? { opacity: 1, y: 0 }
                  : reduceMotion
                    ? { opacity: 0 }
                    : { opacity: 0, y: 12 }
              }
              transition={
                reduceMotion
                  ? REDUCED_INSTANT
                  : {
                      duration: 0.42,
                      delay: KPI_DELAYS[idx] ?? 0,
                      ease: EASE_OUT_STRONG,
                    }
              }
              className={`py-7 sm:px-6 lg:first:pl-0 lg:last:pr-0 ${KPI_CELL_BORDERS[idx]}`}
            >
              <div
                className={`font-mono-tabular text-3xl font-semibold tracking-[-0.03em] sm:text-4xl ${
                  kpi.highlightEmerald ? 'text-[#34D399]' : 'text-[#F4F6FB]'
                }`}
              >
                <AnimatedKpiValue
                  id={kpi.id}
                  fallback={kpi.value}
                  activeRun={activeRun}
                  replayCount={replayCount}
                  reduceMotion={reduceMotion}
                />
              </div>
              <div className="mt-2 text-sm font-medium text-[#F4F6FB]">
                {kpi.label}
              </div>
              <div className="mt-0.5 text-xs text-[#9EA6B5]">{kpi.sublabel}</div>
            </motion.div>
          ))}
        </div>

        {/* Bottom — 2-Column Honest Comparison */}
        <div className="mt-10 grid grid-cols-1 items-stretch gap-6 lg:grid-cols-[1fr_1.35fr]">
          {/* Left Card — Proportional Idle Private Memory (0–350 MiB Shared Axis) */}
          <div className="flex flex-col justify-between rounded-2xl border border-white/[0.08] bg-[#0D0F13] p-5 sm:p-6">
            <div>
              <div className="flex items-start justify-between gap-3">
                <div>
                  <h3 className="text-sm font-semibold text-[#F4F6FB]">
                    Idle Private Memory
                  </h3>
                  <p className="mt-1 text-xs text-[#9EA6B5]">
                    Shared 0–350 MiB scale (PrivateMemorySize64)
                  </p>
                </div>

                <button
                  type="button"
                  onClick={() => setReplayCount((c) => c + 1)}
                  aria-label="Replay idle memory bars and metrics"
                  title="Replay comparison"
                  className="inline-flex min-h-[34px] shrink-0 items-center gap-1.5 rounded-full border border-white/10 bg-[#08090B]/60 px-3 text-xs font-medium text-[#9EA6B5] transition-colors duration-150 hover:border-white/25 hover:text-[#F4F6FB] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-white/35 motion-safe:active:scale-[0.97]"
                >
                  <RotateCcw className="h-3 w-3" />
                  <span>Replay</span>
                </button>
              </div>

              <div className="mt-6 space-y-5">
                {MEMORY_AXIS_ROWS.map((row, idx) => (
                  <div key={row.id}>
                    <div className="mb-2 flex items-center justify-between gap-2 text-xs">
                      <div className="flex items-center gap-2">
                        <span
                          className={
                            row.isMeasured
                              ? 'font-semibold text-[#F4F6FB]'
                              : 'font-medium text-[#9EA6B5]'
                          }
                        >
                          {row.name}
                        </span>
                        <span
                          className={
                            row.isMeasured
                              ? 'rounded-full border border-[#7CE4FF]/25 bg-[#7CE4FF]/10 px-2 py-0.5 text-[10px] font-medium text-[#7CE4FF]'
                              : 'rounded-full border border-white/[0.08] bg-white/[0.03] px-2 py-0.5 text-[10px] text-[#7C8596]'
                          }
                        >
                          {row.badge}
                        </span>
                      </div>
                      <span
                        className={`font-mono-tabular text-xs font-semibold ${
                          row.isMeasured ? 'text-[#7CE4FF]' : 'text-[#9EA6B5]'
                        }`}
                      >
                        {row.valueLabel}
                      </span>
                    </div>

                    {/* Shared 0–350 MiB axis track */}
                    <div className="relative h-2.5 w-full overflow-hidden rounded-full bg-white/[0.05]">
                      {!row.isMeasured && (
                        <div
                          className="absolute inset-y-0 left-0 rounded-l-full bg-white/[0.04]"
                          style={{ width: `${row.startPct}%` }}
                        />
                      )}
                      <div
                        className="absolute inset-y-0"
                        style={{
                          left: `${row.startPct}%`,
                          width: `${row.widthPct}%`,
                        }}
                      >
                        <motion.div
                          key={`${row.id}-${replayCount}`}
                          style={{
                            originX: 0,
                            backgroundColor: row.barColor,
                          }}
                          initial={reduceMotion ? false : { scaleX: 0 }}
                          animate={{ scaleX: activeRun ? 1 : 0 }}
                          transition={
                            reduceMotion
                              ? REDUCED_INSTANT
                              : {
                                  duration: 0.48,
                                  delay: BAR_DELAYS[idx] ?? 0,
                                  ease: EASE_OUT_STRONG,
                                }
                          }
                          className="h-full w-full rounded-full"
                        />
                      </div>
                    </div>
                  </div>
                ))}
              </div>
            </div>

            {/* Shared axis ticks */}
            <div className="mt-6 flex items-center justify-between border-t border-white/[0.07] pt-3 font-mono-tabular text-[11px] text-[#6F7889]">
              <span>0 MiB</span>
              <span>175 MiB</span>
              <span>350 MiB</span>
            </div>
          </div>

          {/* Right Card — Clean 4-Row Architectural Diff */}
          <div className="flex flex-col justify-between overflow-hidden rounded-2xl border border-white/[0.08] bg-[#0D0F13]">
            <div>
              <div className="hidden grid-cols-[0.82fr_1.35fr_1fr_1fr] border-b border-white/[0.08] bg-[#141820]/70 text-[11px] font-semibold uppercase tracking-wider text-[#7C8596] md:grid">
                <span className="px-4 py-3">Area</span>
                <span className="bg-[#7CE4FF]/[0.05] px-4 py-3 text-[#7CE4FF]">
                  OxiDIR.exe
                </span>
                <span className="px-4 py-3">WinUI 3 / .NET</span>
                <span className="px-4 py-3">Electron / WebView2</span>
              </div>

              <div className="divide-y divide-white/[0.06]">
                {ARCHITECTURE_DIFF_ROWS.map((row, idx) => (
                  <motion.div
                    key={row.area}
                    initial={reduceMotion ? { opacity: 0 } : { opacity: 0, y: 8 }}
                    animate={
                      activeRun
                        ? { opacity: 1, y: 0 }
                        : reduceMotion
                          ? { opacity: 0 }
                          : { opacity: 0, y: 8 }
                    }
                    transition={
                      reduceMotion
                        ? REDUCED_INSTANT
                        : {
                            duration: 0.34,
                            delay: DIFF_DELAYS[idx] ?? 0,
                            ease: EASE_OUT_STRONG,
                          }
                    }
                    className="grid grid-cols-1 gap-2 px-4 py-3.5 text-xs md:grid-cols-[0.82fr_1.35fr_1fr_1fr] md:items-stretch md:gap-0 md:p-0"
                  >
                    <div className="flex items-center font-semibold text-[#F4F6FB] md:px-4 md:py-4">
                      {row.area}
                    </div>

                    <div className="flex items-start justify-between gap-3 rounded-lg bg-[#7CE4FF]/[0.05] px-3 py-2 md:items-center md:rounded-none md:px-4 md:py-4">
                      <span className="shrink-0 text-[11px] text-[#7CE4FF] md:hidden">
                        OxiDIR.exe
                      </span>
                      <span className="text-right font-medium text-[#F4F6FB] md:text-left">
                        {row.oxidir}
                      </span>
                    </div>

                    <div className="flex items-start justify-between gap-3 md:items-center md:px-4 md:py-4">
                      <span className="shrink-0 text-[11px] text-[#7C8596] md:hidden">
                        WinUI 3 / .NET
                      </span>
                      <span className="text-right text-[#8D96A6] md:text-left">
                        {row.winui}
                      </span>
                    </div>

                    <div className="flex items-start justify-between gap-3 md:items-center md:px-4 md:py-4">
                      <span className="shrink-0 text-[11px] text-[#7C8596] md:hidden">
                        Electron / WebView2
                      </span>
                      <span className="text-right text-[#8D96A6] md:text-left">
                        {row.electron}
                      </span>
                    </div>
                  </motion.div>
                ))}
              </div>
            </div>
          </div>
        </div>

        {/* Single Clean Methodology Footer Line */}
        <p className="mt-5 flex items-start gap-2 text-[11px] leading-relaxed text-[#7C8596]">
          <Cpu className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#7C8596]" />
          <span>
            OxiDIR figures are local Windows 11 x64 samples (
            <span className="font-mono-tabular text-[#9EA6B5]">v0.1.0-beta</span>,{' '}
            <span className="font-mono-tabular text-[#9EA6B5]">PrivateMemorySize64</span>,{' '}
            <span className="font-mono-tabular text-[#9EA6B5]">bench_win32_scan_100k_real_fs</span>
            ); the other two columns describe typical runtime architectures rather than third-party benchmark runs.
          </span>
        </p>
      </div>
    </section>
  );
}
