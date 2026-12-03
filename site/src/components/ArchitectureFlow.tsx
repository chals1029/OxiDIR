import { useRef, useState, type KeyboardEvent } from 'react';
import { AnimatePresence, motion, useReducedMotion } from 'motion/react';
import { ShieldCheck } from 'lucide-react';
import { THREAD_MAP_NODES } from '../data/oxidirData';
import {
  EASE_OUT_STRONG,
  REDUCED_INSTANT,
  SPRING_SNAP,
} from '../lib/motionTokens';

const INSPECTOR_TRANSITION = {
  duration: 0.16,
  ease: EASE_OUT_STRONG,
} as const;

export function ArchitectureFlow() {
  const [selectedIndex, setSelectedIndex] = useState(0);
  const tabRefs = useRef<(HTMLButtonElement | null)[]>([]);
  const reduceMotion = Boolean(useReducedMotion());

  const mainNode = THREAD_MAP_NODES[0];
  const workerNodes = THREAD_MAP_NODES.slice(1);
  const activeNode = THREAD_MAP_NODES[selectedIndex] ?? mainNode;

  const handleNodeKeyDown = (e: KeyboardEvent<HTMLButtonElement>, idx: number) => {
    let nextIdx: number | null = null;
    if (e.key === 'ArrowRight' || e.key === 'ArrowDown') {
      nextIdx = (idx + 1) % THREAD_MAP_NODES.length;
    } else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') {
      nextIdx = (idx - 1 + THREAD_MAP_NODES.length) % THREAD_MAP_NODES.length;
    } else if (e.key === 'Home') {
      nextIdx = 0;
    } else if (e.key === 'End') {
      nextIdx = THREAD_MAP_NODES.length - 1;
    }

    if (nextIdx !== null) {
      e.preventDefault();
      setSelectedIndex(nextIdx);
      tabRefs.current[nextIdx]?.focus();
    }
  };

  return (
    <section
      id="architecture"
      className="border-t border-white/[0.08] py-20 sm:py-24"
    >
      <div className="mx-auto max-w-5xl px-4 sm:px-6">
        {/* Crisp Section Header */}
        <div className="mb-10 max-w-2xl">
          <h2 className="text-2xl font-bold tracking-[-0.03em] text-[#F4F6FB] sm:text-4xl">
            Non-blocking from NTFS handle to GPU frame.
          </h2>
          <p className="mt-2 text-sm text-[#9EA6B5]">
            Every Win32 scan, COM STA file operation, and thumbnail decode runs off the UI main thread, with generation counters canceling stale scans and cancel flags stopping active jobs.
          </p>
        </div>

        {/* Unified 2-Lane Thread Map + Live Inspector */}
        <div className="grid grid-cols-1 items-stretch gap-5 lg:grid-cols-[1.35fr_0.95fr]">
          {/* Left Panel — Unified 2-Lane Thread Map */}
          <div
            role="tablist"
            aria-label="OxiDIR thread architecture nodes"
            className="rounded-2xl border border-white/[0.08] bg-[#0B0D11] p-5 sm:p-6"
          >
            {/* Lane 1 Header */}
            <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2 font-mono-tabular text-[11px]">
                <span className="font-semibold tracking-wider text-[#F4F6FB]">
                  UI MAIN THREAD
                </span>
                <span className="text-[#6F7889]">·</span>
                <span className="text-[#9EA6B5]">src/ui/</span>
              </div>
              <span className="inline-flex items-center gap-1.5 font-mono-tabular text-[11px] font-medium text-[#34D399]">
                <span className="h-1.5 w-1.5 rounded-full bg-[#34D399]" />
                0 ms blocking
              </span>
            </div>

            {/* Node 0: Full-width Main Thread UI */}
            <button
              ref={(el) => {
                tabRefs.current[0] = el;
              }}
              type="button"
              role="tab"
              id={`arch-tab-${mainNode.id}`}
              aria-selected={selectedIndex === 0}
              aria-controls="arch-inspector"
              tabIndex={selectedIndex === 0 ? 0 : -1}
              onClick={() => setSelectedIndex(0)}
              onKeyDown={(e) => handleNodeKeyDown(e, 0)}
              className={`node-interactive relative w-full overflow-hidden rounded-xl border p-4 text-left motion-safe:active:scale-[0.985] ${
                selectedIndex === 0
                  ? 'border-transparent bg-transparent'
                  : 'border-white/[0.08] bg-[#0F1218]'
              }`}
            >
              {selectedIndex === 0 && (
                <motion.span
                  layoutId="arch-active-ring"
                  transition={reduceMotion ? REDUCED_INSTANT : SPRING_SNAP}
                  aria-hidden="true"
                  className="pointer-events-none absolute inset-0 rounded-xl border border-[#7CE4FF]/55 bg-[#7CE4FF]/[0.06]"
                />
              )}

              <div className="relative z-10">
                <div className="flex items-center justify-between gap-2">
                  <span className="text-sm font-semibold text-[#F4F6FB]">
                    {mainNode.title}
                  </span>
                  <span
                    className={`h-2 w-2 shrink-0 rounded-full transition-colors duration-150 ${
                      selectedIndex === 0 ? 'bg-[#34D399]' : 'bg-white/20'
                    }`}
                  />
                </div>
                <span className="mt-1.5 block text-xs leading-relaxed text-[#9EA6B5]">
                  Virtualized GPU list, dual-pane state, 4 live themes, instant{' '}
                  <code className="font-mono-tabular text-[#34D399]">0 ms</code>{' '}
                  <code className="font-mono-tabular text-[#EAEFF6]">DirCache</code> reads.
                </span>
              </div>
            </button>

            {/* Clean Connector Bus with Living GPU Data-Packet Pulses */}
            <div className="relative my-4 flex h-11 items-center justify-center">
              <div
                aria-hidden="true"
                className="pointer-events-none absolute inset-0 z-0"
              >
                {/* Center stem */}
                <div className="absolute left-1/2 top-0 h-full w-px -translate-x-1/2 bg-white/[0.12]" />
                {!reduceMotion && (
                  <span
                    className="arch-packet-dot absolute left-1/2 top-1/2 h-[2.5px] w-[2.5px] -translate-x-1/2 -translate-y-1/2 rounded-full bg-[#7CE4FF] shadow-[0_0_6px_#7CE4FF]"
                    style={{ animationDelay: '0s' }}
                  />
                )}

                {/* Left & Right parallel worker stems */}
                <div className="hidden sm:block">
                  <div className="absolute left-1/4 right-1/4 top-1/2 h-px -translate-y-1/2 bg-white/[0.12]" />
                  <div className="absolute bottom-0 left-1/4 h-1/2 w-px bg-white/[0.12]" />
                  <div className="absolute bottom-0 right-1/4 h-1/2 w-px bg-white/[0.12]" />

                  {!reduceMotion && (
                    <>
                      <span
                        className="arch-packet-dot absolute left-1/4 top-[62%] h-[2.5px] w-[2.5px] -translate-x-1/2 rounded-full bg-[#7CE4FF] shadow-[0_0_6px_#7CE4FF]"
                        style={{ animationDelay: '0.7s' }}
                      />
                      <span
                        className="arch-packet-dot absolute left-3/4 top-[62%] h-[2.5px] w-[2.5px] -translate-x-1/2 rounded-full bg-[#7CE4FF] shadow-[0_0_6px_#7CE4FF]"
                        style={{ animationDelay: '1.4s' }}
                      />
                    </>
                  )}
                </div>
              </div>

              <span className="relative z-10 rounded-full border border-white/10 bg-[#0B0D11] px-3 py-1 font-mono-tabular text-[11px] text-[#9EA6B5]">
                AtomicU64 cancel · async channels
              </span>
            </div>

            {/* Lane 2 Header */}
            <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2 font-mono-tabular text-[11px]">
                <span className="font-semibold tracking-wider text-[#F4F6FB]">
                  ISOLATED OFF-THREAD WORKERS
                </span>
                <span className="text-[#6F7889]">·</span>
                <span className="text-[#9EA6B5]">src/fs/ (off-thread)</span>
              </div>
              <span className="inline-flex items-center gap-1.5 font-mono-tabular text-[11px] font-medium text-[#7CE4FF]">
                <span className="h-1.5 w-1.5 rounded-full bg-[#7CE4FF]" />
                Parallel
              </span>
            </div>

            {/* Nodes 1–4: 4 Clickable Parallel Worker Buttons */}
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              {workerNodes.map((node, offset) => {
                const idx = offset + 1;
                const selected = selectedIndex === idx;
                return (
                  <button
                    key={node.id}
                    ref={(el) => {
                      tabRefs.current[idx] = el;
                    }}
                    type="button"
                    role="tab"
                    id={`arch-tab-${node.id}`}
                    aria-selected={selected}
                    aria-controls="arch-inspector"
                    tabIndex={selected ? 0 : -1}
                    onClick={() => setSelectedIndex(idx)}
                    onKeyDown={(e) => handleNodeKeyDown(e, idx)}
                    className={`node-interactive relative flex flex-col justify-between overflow-hidden rounded-xl border p-3.5 text-left motion-safe:active:scale-[0.985] ${
                      selected
                        ? 'border-transparent bg-transparent'
                        : 'border-white/[0.08] bg-[#0F1218]'
                    }`}
                  >
                    {selected && (
                      <motion.span
                        layoutId="arch-active-ring"
                        transition={reduceMotion ? REDUCED_INSTANT : SPRING_SNAP}
                        aria-hidden="true"
                        className="pointer-events-none absolute inset-0 rounded-xl border border-[#7CE4FF]/55 bg-[#7CE4FF]/[0.06]"
                      />
                    )}

                    <div className="relative z-10 w-full">
                      <div className="flex items-center justify-between gap-2">
                        <span className="text-[13px] font-semibold text-[#F4F6FB]">
                          {node.title}
                        </span>
                        <span
                          className={`h-2 w-2 shrink-0 rounded-full transition-colors duration-150 ${
                            selected ? 'bg-[#7CE4FF]' : 'bg-white/20'
                          }`}
                        />
                      </div>
                      <span className="mt-1 block font-mono-tabular text-[10.5px] text-[#7C8596]">
                        {node.shortModules}
                      </span>
                    </div>
                    <span className="relative z-10 mt-2.5 block text-xs leading-relaxed text-[#9EA6B5]">
                      {node.summary}
                    </span>
                  </button>
                );
              })}
            </div>
          </div>

          {/* Right Panel — Live Module Inspector */}
          <div
            id="arch-inspector"
            role="tabpanel"
            aria-labelledby={`arch-tab-${activeNode.id}`}
            aria-live="polite"
            tabIndex={0}
            className="rounded-2xl border border-white/[0.08] bg-[#0D0F13] p-6 focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-white/35"
          >
            <AnimatePresence mode="wait" initial={false}>
              <motion.div
                key={activeNode.id}
                initial={reduceMotion ? { opacity: 0 } : { opacity: 0, y: 6 }}
                animate={{ opacity: 1, y: 0 }}
                exit={reduceMotion ? { opacity: 0 } : { opacity: 0, y: -4 }}
                transition={reduceMotion ? REDUCED_INSTANT : INSPECTOR_TRANSITION}
                className="flex h-full flex-col justify-between"
              >
                <div>
                  <div className="flex items-center justify-between gap-2">
                    <span
                      className={`font-mono-tabular rounded-full border px-2.5 py-0.5 text-[11px] font-semibold ${
                        activeNode.lane === 'main'
                          ? 'border-[#34D399]/30 bg-[#34D399]/10 text-[#34D399]'
                          : 'border-[#7CE4FF]/30 bg-[#7CE4FF]/10 text-[#7CE4FF]'
                      }`}
                    >
                      {activeNode.laneBadge}
                    </span>
                  </div>

                  <h3 className="mt-4 text-xl font-semibold tracking-[-0.02em] text-[#F4F6FB]">
                    {activeNode.title}
                  </h3>

                  <p className="mt-2.5 text-sm leading-relaxed text-[#9EA6B5]">
                    {activeNode.description}
                  </p>

                  <div className="mt-6">
                    <span className="block text-[11px] font-semibold uppercase tracking-wider text-[#7C8596]">
                      Source Modules
                    </span>
                    <div className="mt-2 flex flex-wrap gap-1.5">
                      {activeNode.sourceModules.map((mod) => (
                        <span
                          key={mod}
                          className="font-mono-tabular rounded-lg border border-white/[0.08] bg-[#08090B]/70 px-2.5 py-1 text-[11px] text-[#EAEFF6]"
                        >
                          {mod}
                        </span>
                      ))}
                    </div>
                  </div>

                  <div className="mt-5">
                    <span className="block text-[11px] font-semibold uppercase tracking-wider text-[#7C8596]">
                      Win32 / Engine Primitives
                    </span>
                    <div className="mt-2 flex flex-wrap gap-1.5">
                      {activeNode.primitives.map((prim) => (
                        <span
                          key={prim}
                          className="font-mono-tabular rounded-lg border border-white/[0.06] bg-white/[0.03] px-2.5 py-1 text-[11px] text-[#9EA6B5]"
                        >
                          {prim}
                        </span>
                      ))}
                    </div>
                  </div>
                </div>

                <div className="mt-6 rounded-xl border border-[#34D399]/20 bg-[#34D399]/[0.06] p-3.5">
                  <div className="flex items-start gap-2.5">
                    <ShieldCheck className="mt-0.5 h-4 w-4 shrink-0 text-[#34D399]" />
                    <div>
                      <span className="block text-[11px] font-semibold uppercase tracking-wider text-[#34D399]">
                        Never-Freeze Guarantee
                      </span>
                      <p className="mt-1 text-xs leading-relaxed text-[#C7D2DE]">
                        {activeNode.guarantee}
                      </p>
                    </div>
                  </div>
                </div>
              </motion.div>
            </AnimatePresence>
          </div>
        </div>
      </div>
    </section>
  );
}
