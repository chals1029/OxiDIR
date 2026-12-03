import { useRef, useState, type KeyboardEvent } from 'react';
import { motion, useReducedMotion } from 'motion/react';
import { Pause, Play } from 'lucide-react';
import { PIPELINE_STAGES } from '../data/oxidirData';
import { UI_FAST } from '../lib/motionTokens';

const NODE_POSITIONS = [
  { x: 24, y: 36, w: 190, h: 78 },
  { x: 252, y: 36, w: 190, h: 78 },
  { x: 480, y: 36, w: 190, h: 78 },
  { x: 708, y: 36, w: 190, h: 78 },
] as const;

export function ArchitectureFlow() {
  const [selectedIndex, setSelectedIndex] = useState(0);
  const [pulsePaused, setPulsePaused] = useState(false);
  const tabRefs = useRef<(HTMLButtonElement | null)[]>([]);
  const reduceMotion = useReducedMotion();

  const activeStage = PIPELINE_STAGES[selectedIndex];
  const activeNode = NODE_POSITIONS[selectedIndex];
  const animatePulse = !reduceMotion && !pulsePaused;

  const handleTabKeyDown = (e: KeyboardEvent<HTMLButtonElement>, idx: number) => {
    let nextIdx: number | null = null;
    if (e.key === 'ArrowRight' || e.key === 'ArrowDown') {
      nextIdx = (idx + 1) % PIPELINE_STAGES.length;
    } else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') {
      nextIdx = (idx - 1 + PIPELINE_STAGES.length) % PIPELINE_STAGES.length;
    } else if (e.key === 'Home') {
      nextIdx = 0;
    } else if (e.key === 'End') {
      nextIdx = PIPELINE_STAGES.length - 1;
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
        {/* Section Header */}
        <div className="mb-10 flex flex-col items-start justify-between gap-4 sm:flex-row sm:items-end">
          <div>
            <h2 className="text-2xl font-bold tracking-[-0.03em] text-[#F4F6FB] sm:text-4xl">
              Non-blocking from NTFS handle to GPUI frame.
            </h2>
            <p className="mt-2 max-w-2xl text-sm text-[#9EA6B5]">
              Every Win32 scan, COM STA file operation, and thumbnail decode runs off the Zed GPUI 0.2.2 render thread with generation cancellation.
            </p>
          </div>

          <button
            type="button"
            onClick={() => setPulsePaused((prev) => !prev)}
            aria-pressed={pulsePaused}
            className="hidden min-h-[40px] shrink-0 items-center gap-1.5 rounded-full border border-white/10 bg-[#0D0F13] px-3.5 text-xs font-medium text-[#9EA6B5] transition-colors duration-150 hover:border-white/25 hover:text-[#F4F6FB] motion-safe:active:scale-[0.97] md:inline-flex"
          >
            {pulsePaused ? (
              <>
                <Play className="h-3.5 w-3.5 text-[#7CE4FF]" />
                <span>Resume Signal</span>
              </>
            ) : (
              <>
                <Pause className="h-3.5 w-3.5 text-[#9EA6B5]" />
                <span>Pause Signal</span>
              </>
            )}
          </button>
        </div>

        {/* Desktop Interactive SVG Pipeline Schematic */}
        <div className="mb-6 hidden overflow-hidden rounded-2xl border border-white/[0.08] bg-[#0B0D11] p-4 md:block">
          <svg
            viewBox="0 0 920 190"
            className="h-auto w-full select-none"
            role="img"
            aria-label="OxiDIR four-stage non-blocking Win32 and GPUI pipeline schematic"
          >
            <defs>
              <linearGradient id="oxiPipelineGrad" x1="0%" y1="0%" x2="100%" y2="0%">
                <stop offset="0%" stopColor="rgba(124,228,255,0.28)" />
                <stop offset="50%" stopColor="rgba(88,184,255,0.65)" />
                <stop offset="100%" stopColor="rgba(52,211,153,0.5)" />
              </linearGradient>
            </defs>

            <line
              x1={214}
              y1={75}
              x2={708}
              y2={75}
              stroke="url(#oxiPipelineGrad)"
              strokeWidth={2}
            />

            {animatePulse && (
              <motion.circle
                r={4.5}
                fill="#7CE4FF"
                cy={75}
                initial={{ cx: 214, opacity: 0.9 }}
                animate={{ cx: [214, 708], opacity: [0.35, 1, 0.35] }}
                transition={{ duration: 2.6, repeat: Infinity, ease: 'linear' }}
              />
            )}

            {/* Watch + generation cancel loop */}
            <path
              d="M 803 114 L 803 156 L 119 156 L 119 118"
              fill="none"
              stroke="rgba(52, 211, 153, 0.42)"
              strokeWidth={1.5}
              strokeDasharray="5 5"
            />
            <polygon points="119,114 114,123 124,123" fill="rgba(52, 211, 153, 0.72)" />
            <rect
              x={318}
              y={144}
              width={284}
              height={22}
              rx={11}
              fill="#0D0F13"
              stroke="rgba(52, 211, 153, 0.34)"
              strokeWidth={1}
            />
            <text
              x={460}
              y={159}
              textAnchor="middle"
              fill="#34D399"
              fontSize="10.5"
              fontFamily="JetBrains Mono, monospace"
            >
              ReadDirectoryChangesW 250ms · AtomicU64 cancel
            </text>

            {PIPELINE_STAGES.map((stage, idx) => {
              const pos = NODE_POSITIONS[idx];
              const isSelected = idx === selectedIndex;

              return (
                <g
                  key={stage.id}
                  onClick={() => setSelectedIndex(idx)}
                  className="cursor-pointer"
                >
                  <rect
                    x={pos.x}
                    y={pos.y}
                    width={pos.w}
                    height={pos.h}
                    rx={14}
                    fill={isSelected ? '#141B24' : '#0F131A'}
                    stroke={isSelected ? '#7CE4FF' : 'rgba(255,255,255,0.1)'}
                    strokeWidth={isSelected ? 1.6 : 1}
                  />
                  <text
                    x={pos.x + 14}
                    y={pos.y + 23}
                    fill={isSelected ? '#7CE4FF' : '#7C8596'}
                    fontSize="10.5"
                    fontWeight="600"
                    fontFamily="JetBrains Mono, monospace"
                  >
                    STAGE {stage.step}
                  </text>
                  <text
                    x={pos.x + 14}
                    y={pos.y + 45}
                    fill="#F4F6FB"
                    fontSize="12.5"
                    fontWeight="600"
                    fontFamily="Geist, sans-serif"
                  >
                    {stage.title}
                  </text>
                  <text
                    x={pos.x + 14}
                    y={pos.y + 64}
                    fill="#9EA6B5"
                    fontSize="10"
                    fontFamily="JetBrains Mono, monospace"
                  >
                    {stage.shortTag}
                  </text>
                </g>
              );
            })}

            <circle
              cx={activeNode.x + activeNode.w - 16}
              cy={activeNode.y + 19}
              r={3.5}
              fill="#34D399"
            />
          </svg>
        </div>

        {/* 4 Clickable Stage Tabs */}
        <div
          role="tablist"
          aria-label="OxiDIR architecture pipeline stages"
          className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-4"
        >
          {PIPELINE_STAGES.map((stage, idx) => {
            const selected = idx === selectedIndex;
            return (
              <button
                key={stage.id}
                ref={(el) => {
                  tabRefs.current[idx] = el;
                }}
                type="button"
                role="tab"
                id={`pipeline-tab-${stage.id}`}
                aria-selected={selected}
                aria-controls="pipeline-inspector"
                tabIndex={selected ? 0 : -1}
                onClick={() => setSelectedIndex(idx)}
                onKeyDown={(e) => handleTabKeyDown(e, idx)}
                className={`hover-lift flex min-h-[112px] flex-col items-start justify-between rounded-2xl border p-4 text-left transition-colors duration-150 motion-safe:active:scale-[0.98] ${
                  selected
                    ? 'border-[#58B8FF]/70 bg-[#141820] shadow-[0_0_0_1px_rgba(124,228,255,0.2)]'
                    : 'border-white/[0.08] bg-[#0D0F13] hover:border-white/[0.18]'
                }`}
              >
                <div className="flex w-full items-center justify-between gap-2">
                  <span
                    className={`font-mono-tabular text-[11px] font-semibold ${
                      selected ? 'text-[#7CE4FF]' : 'text-[#7C8596]'
                    }`}
                  >
                    {stage.step}
                  </span>
                  <span
                    className={`h-2 w-2 rounded-full ${
                      selected ? 'bg-[#7CE4FF]' : 'bg-white/15'
                    }`}
                  />
                </div>

                <div className="mt-2.5">
                  <span className="block text-sm font-semibold text-[#F4F6FB]">
                    {stage.title}
                  </span>
                  <span className="mt-1 block text-xs leading-relaxed text-[#9EA6B5]">
                    {stage.shortDesc}
                  </span>
                </div>
              </button>
            );
          })}
        </div>

        {/* Live Module Inspector Panel */}
        <motion.div
          key={activeStage.id}
          id="pipeline-inspector"
          role="tabpanel"
          aria-labelledby={`pipeline-tab-${activeStage.id}`}
          aria-live="polite"
          tabIndex={0}
          initial={reduceMotion ? false : { opacity: 0.72 }}
          animate={{ opacity: 1 }}
          transition={UI_FAST}
          className="smoked-panel mt-4 rounded-2xl p-5 focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[#7CE4FF]/50 sm:p-6"
        >
          <div className="flex flex-col justify-between gap-2 border-b border-white/[0.07] pb-3.5 sm:flex-row sm:items-center">
            <div className="flex items-center gap-2.5">
              <span className="font-mono-tabular rounded-full border border-[#7CE4FF]/30 bg-[#7CE4FF]/10 px-2.5 py-0.5 text-[11px] font-semibold text-[#7CE4FF]">
                Stage {activeStage.step}
              </span>
              <h3 className="text-base font-semibold text-[#F4F6FB]">
                {activeStage.title}
              </h3>
            </div>
            <span className="font-mono-tabular text-xs text-[#9EA6B5]">
              {activeStage.modulePath}
            </span>
          </div>

          <p className="mt-3.5 text-sm leading-relaxed text-[#9EA6B5]">
            {activeStage.detail}
          </p>

          <div className="mt-4 flex flex-wrap gap-2">
            {activeStage.chips.map((chip) => (
              <span
                key={chip}
                className="font-mono-tabular rounded-lg border border-white/[0.08] bg-[#08090B]/70 px-3 py-1.5 text-[11px] text-[#F4F6FB]"
              >
                {chip}
              </span>
            ))}
          </div>
        </motion.div>
      </div>
    </section>
  );
}
