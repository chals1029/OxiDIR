import { useRef, useState, type KeyboardEvent } from 'react';
import { motion, useInView, useReducedMotion } from 'motion/react';
import { Check, Cpu, FolderKanban, RotateCcw, ShieldCheck } from 'lucide-react';
import {
  ARCHITECTURE_MATRIX_ROWS,
  VERIFIED_METRIC_LANES,
  WORKLOAD_PROFILES,
  type WorkloadProfileId,
} from '../data/oxidirData';
import {
  COMPARE_REFERENCE_TRANSITION,
  REDUCED_INSTANT,
  SPRING_BAR,
} from '../lib/motionTokens';

const TONE_CLASSES = {
  emerald: {
    dot: 'bg-[#34D399]',
    bar: 'bg-[#34D399]',
    text: 'text-[#34D399]',
  },
  ice: {
    dot: 'bg-[#7CE4FF]',
    bar: 'bg-gradient-to-r from-[#58B8FF] to-[#7CE4FF] shadow-[0_0_16px_rgba(124,228,255,0.36)]',
    text: 'text-[#7CE4FF]',
  },
  cyan: {
    dot: 'bg-[#58B8FF]',
    bar: 'bg-[#58B8FF]/85',
    text: 'text-[#58B8FF]',
  },
} as const;

export function SpeedCompare() {
  const [profileId, setProfileId] = useState<WorkloadProfileId>('100k-scan');
  const [replayCount, setReplayCount] = useState(0);
  const sectionRef = useRef<HTMLElement | null>(null);
  const tabRefs = useRef<(HTMLButtonElement | null)[]>([]);
  const isInView = useInView(sectionRef, { once: true, amount: 0.15 });
  const reduceMotion = useReducedMotion();

  const activeRun = Boolean(reduceMotion) || isInView || replayCount > 0;
  const activeProfile =
    WORKLOAD_PROFILES.find((p) => p.id === profileId) ?? WORKLOAD_PROFILES[0];

  const handleProfileKeyDown = (e: KeyboardEvent<HTMLButtonElement>, idx: number) => {
    let nextIdx: number | null = null;
    if (e.key === 'ArrowRight' || e.key === 'ArrowDown') {
      nextIdx = (idx + 1) % WORKLOAD_PROFILES.length;
    } else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') {
      nextIdx = (idx - 1 + WORKLOAD_PROFILES.length) % WORKLOAD_PROFILES.length;
    } else if (e.key === 'Home') {
      nextIdx = 0;
    } else if (e.key === 'End') {
      nextIdx = WORKLOAD_PROFILES.length - 1;
    }

    if (nextIdx !== null) {
      e.preventDefault();
      setProfileId(WORKLOAD_PROFILES[nextIdx].id);
      tabRefs.current[nextIdx]?.focus();
    }
  };

  return (
    <section
      ref={sectionRef}
      id="speed"
      className="border-t border-white/[0.08] py-20 sm:py-24"
    >
      <div className="mx-auto max-w-5xl px-4 sm:px-6">
        {/* Section Header */}
        <div className="mb-10 flex flex-col items-start justify-between gap-5 sm:flex-row sm:items-end">
          <div>
            <h2 className="text-2xl font-bold tracking-[-0.03em] text-[#F4F6FB] sm:text-4xl">
              8.71 MiB binary. 116.88 ms for 100k files.
            </h2>
            <p className="mt-2 max-w-2xl text-sm text-[#9EA6B5]">
              Local Windows 11 x64 release measurements for OxiDIR.exe alongside WinUI 3 and Electron/WebView2 architectural stacks.
            </p>
          </div>

          <button
            type="button"
            onClick={() => setReplayCount((c) => c + 1)}
            aria-label="Replay telemetry bars"
            title="Replay comparison"
            className="inline-flex min-h-[44px] shrink-0 items-center gap-2 rounded-full border border-white/10 bg-[#0D0F13] px-4 text-xs font-medium text-[#9EA6B5] transition-colors duration-150 hover:border-white/25 hover:text-[#F4F6FB] motion-safe:active:scale-[0.97]"
          >
            <RotateCcw className="h-3.5 w-3.5" />
            <span>Replay</span>
          </button>
        </div>

        {/* GPU scaleX Telemetry Bars */}
        <div className="border-y border-white/[0.08] py-8">
          <div className="mb-5 flex flex-wrap items-baseline justify-between gap-2">
            <h3 className="text-sm font-semibold tracking-[-0.01em] text-[#F4F6FB]">
              Measured OxiDIR.exe Local Windows 11 x64 Samples
            </h3>
            <span className="font-mono-tabular text-[11px] text-[#7C8596]">
              v0.1.0-beta · 1 process · 0 child processes
            </span>
          </div>

          <div className="space-y-5">
            {VERIFIED_METRIC_LANES.map((item) => {
              const tone = TONE_CLASSES[item.tone];
              const isFocusedProfile = item.id === profileId;

              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => setProfileId(item.id)}
                  aria-pressed={isFocusedProfile}
                  className={`grid w-full cursor-pointer grid-cols-1 items-center gap-2.5 rounded-xl border px-3 py-2.5 text-left transition-colors duration-150 md:grid-cols-[210px_1fr_230px] md:gap-4 ${
                    isFocusedProfile
                      ? 'border-white/[0.12] bg-[#0D0F13]'
                      : 'border-transparent hover:border-white/[0.06] hover:bg-[#0D0F13]/50'
                  }`}
                >
                  <div className="flex items-center justify-between gap-2 md:block">
                    <div className="flex items-center gap-2">
                      <span className={`h-2 w-2 shrink-0 rounded-full ${tone.dot}`} />
                      <span className="text-sm font-semibold text-[#F4F6FB]">
                        {item.label}
                      </span>
                    </div>
                    <span className="font-mono-tabular block text-[11px] text-[#7C8596] md:mt-0.5 md:pl-4">
                      {item.tag}
                    </span>
                  </div>

                  <div className="relative flex h-7 items-center">
                    <div className="relative h-2.5 w-full rounded-full bg-white/[0.05]">
                      <div className="h-full" style={{ width: `${item.barPct}%` }}>
                        <motion.div
                          key={`${item.id}-${replayCount}`}
                          style={{ originX: 0 }}
                          initial={reduceMotion ? false : { scaleX: 0 }}
                          animate={{ scaleX: activeRun ? 1 : 0 }}
                          transition={
                            reduceMotion
                              ? REDUCED_INSTANT
                              : isFocusedProfile
                                ? SPRING_BAR
                                : COMPARE_REFERENCE_TRANSITION
                          }
                          className={`h-full w-full rounded-full ${tone.bar}`}
                        />
                      </div>
                    </div>
                  </div>

                  <div className="md:text-right">
                    <span className={`font-mono-tabular block text-xs font-semibold ${tone.text}`}>
                      {item.valueLabel}
                    </span>
                    <span className="mt-0.5 block text-[11px] text-[#7C8596]">
                      {item.detailNote}
                    </span>
                  </div>
                </button>
              );
            })}
          </div>
        </div>

        {/* Interactive Workload Profile Tabs (WAI-ARIA APG Tabs) */}
        <div className="mt-10">
          <div className="mb-4 flex flex-col items-start justify-between gap-3 sm:flex-row sm:items-center">
            <div>
              <h3 className="text-sm font-semibold text-[#F4F6FB]">
                Workload Profiles
              </h3>
              <p className="text-xs text-[#7C8596]">
                Inspect how OxiDIR handles enumeration, cache hits, memory, and distribution.
              </p>
            </div>

            <div
              role="tablist"
              aria-label="OxiDIR workload profiles"
              className="flex w-full flex-wrap gap-1.5 rounded-2xl border border-white/[0.08] bg-[#0D0F13] p-1 sm:w-auto sm:rounded-full"
            >
              {WORKLOAD_PROFILES.map((profile, idx) => {
                const selected = profile.id === profileId;
                return (
                  <button
                    key={profile.id}
                    ref={(el) => {
                      tabRefs.current[idx] = el;
                    }}
                    type="button"
                    role="tab"
                    id={`workload-tab-${profile.id}`}
                    aria-selected={selected}
                    aria-controls="workload-panel"
                    tabIndex={selected ? 0 : -1}
                    onClick={() => setProfileId(profile.id)}
                    onKeyDown={(e) => handleProfileKeyDown(e, idx)}
                    className={`min-h-[38px] flex-1 rounded-full px-3.5 py-1.5 text-xs font-medium transition-colors duration-150 motion-safe:active:scale-[0.97] sm:flex-initial ${
                      selected
                        ? 'bg-[#EAEFF6] text-[#08090B] shadow-sm'
                        : 'text-[#9EA6B5] hover:text-[#F4F6FB]'
                    }`}
                  >
                    {profile.shortLabel}
                  </button>
                );
              })}
            </div>
          </div>

          <div
            role="tabpanel"
            id="workload-panel"
            aria-labelledby={`workload-tab-${activeProfile.id}`}
            aria-live="polite"
            tabIndex={0}
            className="smoked-panel rounded-2xl p-5 focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[#7CE4FF]/50 sm:p-6"
          >
            <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-4">
              <div>
                <span className="text-[11px] font-medium uppercase tracking-wider text-[#7C8596]">
                  {activeProfile.headlineMetricLabel}
                </span>
                <p className="font-mono-tabular mt-1 text-base font-semibold text-[#7CE4FF]">
                  {activeProfile.headlineMetric}
                </p>
              </div>
              <div>
                <span className="text-[11px] font-medium uppercase tracking-wider text-[#7C8596]">
                  {activeProfile.mechanismLabel}
                </span>
                <p className="font-mono-tabular mt-1 text-sm font-semibold text-[#F4F6FB]">
                  {activeProfile.mechanism}
                </p>
              </div>
              <div>
                <span className="text-[11px] font-medium uppercase tracking-wider text-[#7C8596]">
                  {activeProfile.threadModelLabel}
                </span>
                <p className="font-mono-tabular mt-1 text-sm font-semibold text-[#34D399]">
                  {activeProfile.threadModel}
                </p>
              </div>
              <div>
                <span className="text-[11px] font-medium uppercase tracking-wider text-[#7C8596]">
                  {activeProfile.referenceNoteLabel}
                </span>
                <p className="font-mono-tabular mt-1 text-sm font-semibold text-[#58B8FF]">
                  {activeProfile.referenceNote}
                </p>
              </div>
            </div>

            <p className="mt-4 border-t border-white/[0.07] pt-3.5 text-xs leading-relaxed text-[#9EA6B5]">
              {activeProfile.summary}
            </p>
          </div>
        </div>

        {/* 3-Column Honest Architectural Matrix */}
        <div className="mt-10 overflow-hidden rounded-2xl border border-white/[0.08] bg-[#0D0F13]">
          <div className="hidden grid-cols-[1.05fr_1.1fr_1fr_1fr] border-b border-white/[0.08] bg-[#141820]/70 px-5 py-3 text-[11px] font-semibold uppercase tracking-wider text-[#7C8596] md:grid">
            <span>Area</span>
            <span className="text-[#7CE4FF]">OxiDIR.exe (Local Win11 Sample)</span>
            <span>WinUI 3 / Managed (Architectural)</span>
            <span>Electron / WebView2 (Architectural)</span>
          </div>

          <div className="divide-y divide-white/[0.06]">
            {ARCHITECTURE_MATRIX_ROWS.map((row) => (
              <div
                key={row.area}
                className="grid grid-cols-1 gap-2 px-4 py-3.5 text-xs md:grid-cols-[1.05fr_1.1fr_1fr_1fr] md:items-center md:gap-4 md:px-5"
              >
                <span className="font-medium text-[#F4F6FB]">{row.area}</span>

                <div className="flex items-center justify-between gap-2 md:block">
                  <span className="text-[11px] text-[#7C8596] md:hidden">OxiDIR.exe</span>
                  <span className="font-mono-tabular font-semibold text-[#7CE4FF]">
                    {row.oxidir}
                  </span>
                </div>

                <div className="flex items-center justify-between gap-2 md:block">
                  <span className="text-[11px] text-[#7C8596] md:hidden">WinUI 3 / Managed</span>
                  <span className="font-mono-tabular text-[#9EA6B5]">{row.winui}</span>
                </div>

                <div className="flex items-center justify-between gap-2 md:block">
                  <span className="text-[11px] text-[#7C8596] md:hidden">Electron / WebView2</span>
                  <span className="font-mono-tabular text-[#9EA6B5]">{row.electron}</span>
                </div>
              </div>
            ))}
          </div>
        </div>

        {/* Verification Badges & Honest Methodology Footnote */}
        <div className="mt-6 grid grid-cols-1 gap-3 text-xs text-[#9EA6B5] sm:grid-cols-3">
          <div className="flex items-center gap-2">
            <Check className="h-4 w-4 shrink-0 text-[#34D399]" />
            <span>No Electron, WebView2, or .NET</span>
          </div>
          <div className="flex items-center gap-2">
            <FolderKanban className="h-4 w-4 shrink-0 text-[#7CE4FF]" />
            <span>Parallel natural sort &gt;20,000 items</span>
          </div>
          <div className="flex items-center gap-2">
            <ShieldCheck className="h-4 w-4 shrink-0 text-[#58B8FF]" />
            <span>Zero telemetry · GPL-3.0-only</span>
          </div>
        </div>

        <p className="mt-4 flex items-start gap-2 text-[11px] leading-relaxed text-[#7C8596]">
          <Cpu className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#7C8596]" />
          <span>
            Note: OxiDIR figures reflect local Windows 11 x64 samples (
            <span className="font-mono-tabular text-[#9EA6B5]">v0.1.0-beta</span>, binary size{' '}
            <span className="font-mono-tabular text-[#9EA6B5]">9,135,104 B</span>,{' '}
            <span className="font-mono-tabular text-[#9EA6B5]">Get-Process PrivateMemorySize64</span>, and{' '}
            <span className="font-mono-tabular text-[#9EA6B5]">bench_win32_scan_100k_real_fs</span>;{' '}
            <span className="font-mono-tabular text-[#9EA6B5]">WorkingSet64</span> varies with Windows memory management and thumbnail cache). The other columns describe typical runtime architectures rather than third-party benchmark runs.
          </span>
        </p>
      </div>
    </section>
  );
}
