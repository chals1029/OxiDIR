import { useRef, useState, type KeyboardEvent } from 'react';
import { AnimatePresence, motion, useReducedMotion } from 'motion/react';
import { ShieldCheck } from 'lucide-react';
import { THREAD_MAP_NODES, type ArchNodeId } from '../data/oxidirData';
import {
  EASE_OUT_STRONG,
  REDUCED_INSTANT,
  SPRING_SNAP,
} from '../lib/motionTokens';

const INSPECTOR_TRANSITION = {
  duration: 0.16,
  ease: EASE_OUT_STRONG,
} as const;

interface SvgNodePlacement {
  id: ArchNodeId;
  x: number;
  y: number;
  w: number;
  h: number;
}

const SVG_NODES: readonly SvgNodePlacement[] = [
  { id: 'root', x: 16, y: 126, w: 146, h: 64 },
  { id: 'updater', x: 248, y: 26, w: 206, h: 56 },
  { id: 'verify', x: 538, y: 26, w: 206, h: 56 },
  { id: 'ui-main', x: 230, y: 128, w: 186, h: 60 },
  { id: 'gpu-list', x: 470, y: 128, w: 186, h: 60 },
  { id: 'gpu-trim', x: 710, y: 128, w: 186, h: 60 },
  { id: 'scanner', x: 230, y: 256, w: 152, h: 56 },
  { id: 'cache-sort', x: 400, y: 256, w: 152, h: 56 },
  { id: 'shell-ops', x: 570, y: 256, w: 152, h: 56 },
  { id: 'thumbs', x: 740, y: 256, w: 156, h: 56 },
] as const;

const WORKER_FEEDER_PACKETS = [
  { wireId: 'wire-scanner', begin: '0s', fill: '#7CE4FF' },
  { wireId: 'wire-cache', begin: '0.55s', fill: '#9EA6B5' },
  { wireId: 'wire-ops', begin: '1.1s', fill: '#7CE4FF' },
  { wireId: 'wire-thumbs', begin: '1.65s', fill: '#9EA6B5' },
] as const;

export function ArchitectureFlow() {
  const [selectedId, setSelectedId] = useState<ArchNodeId>('ui-main');
  const svgTabRefs = useRef<Record<string, SVGGElement | null>>({});
  const mobileTabRefs = useRef<Record<string, HTMLButtonElement | null>>({});
  const reduceMotion = Boolean(useReducedMotion());

  const activeNode =
    THREAD_MAP_NODES.find((node) => node.id === selectedId) ?? THREAD_MAP_NODES[0];

  const moveSelection = (
    currentIdx: number,
    key: string,
    target: 'svg' | 'mobile',
  ): number | null => {
    let nextIdx: number | null = null;
    if (key === 'ArrowRight' || key === 'ArrowDown') {
      nextIdx = (currentIdx + 1) % THREAD_MAP_NODES.length;
    } else if (key === 'ArrowLeft' || key === 'ArrowUp') {
      nextIdx = (currentIdx - 1 + THREAD_MAP_NODES.length) % THREAD_MAP_NODES.length;
    } else if (key === 'Home') {
      nextIdx = 0;
    } else if (key === 'End') {
      nextIdx = THREAD_MAP_NODES.length - 1;
    }

    if (nextIdx !== null) {
      const nextId = THREAD_MAP_NODES[nextIdx].id;
      setSelectedId(nextId);
      if (target === 'svg') {
        svgTabRefs.current[nextId]?.focus();
      } else {
        mobileTabRefs.current[nextId]?.focus();
      }
    }
    return nextIdx;
  };

  const handleSvgKeyDown = (e: KeyboardEvent<SVGGElement>, idx: number, id: ArchNodeId) => {
    if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      setSelectedId(id);
      return;
    }
    const nextIdx = moveSelection(idx, e.key, 'svg');
    if (nextIdx !== null) {
      e.preventDefault();
    }
  };

  const handleMobileKeyDown = (e: KeyboardEvent<HTMLButtonElement>, idx: number) => {
    const nextIdx = moveSelection(idx, e.key, 'mobile');
    if (nextIdx !== null) {
      e.preventDefault();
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
            Single-EXE Win32 process tree. Every filesystem scan, COM STA operation, and thumbnail decode runs off the UI main thread with cancellation.
          </p>
        </div>

        {/* Desktop Unified SVG Process-Tree Schematic (Sole Desktop Selector) */}
        <div
          role="tablist"
          aria-label="OxiDIR process architecture tree"
          className="hidden w-full overflow-hidden rounded-2xl border border-white/[0.08] bg-[#0B0D11] p-3 md:block"
        >
          <svg
            viewBox="0 0 920 332"
            className="h-auto w-full select-none"
          >
            <defs>
              <filter id="oxidir-ice-glow" x="-60%" y="-60%" width="220%" height="220%">
                <feGaussianBlur stdDeviation="2.6" result="blur" />
                <feMerge>
                  <feMergeNode in="blur" />
                  <feMergeNode in="SourceGraphic" />
                </feMerge>
              </filter>

              <path id="oxidir-spine-flow" d="M 162 158 L 710 158" fill="none" />
              <path id="wire-scanner" d="M 306 256 L 306 188" fill="none" />
              <path id="wire-cache" d="M 476 256 C 476 220, 356 220, 356 188" fill="none" />
              <path id="wire-ops" d="M 646 256 C 646 220, 563 220, 563 188" fill="none" />
              <path id="wire-thumbs" d="M 818 256 L 818 188" fill="none" />
            </defs>

            {/* Subtle Lane Labels in Open Space */}
            <text
              x={248}
              y={16}
              fill="#6F7889"
              fontSize="10"
              fontWeight="600"
              letterSpacing="0.06em"
              fontFamily="JetBrains Mono, ui-monospace, monospace"
            >
              SELF-UPDATER GUARD
            </text>

            <text
              x={16}
              y={282}
              fill="#6F7889"
              fontSize="10"
              fontWeight="600"
              letterSpacing="0.05em"
              fontFamily="JetBrains Mono, ui-monospace, monospace"
            >
              OFF-THREAD WORKERS
            </text>
            <text
              x={16}
              y={297}
              fill="#7C8596"
              fontSize="10"
              fontFamily="JetBrains Mono, ui-monospace, monospace"
            >
              src/fs/ (parallel)
            </text>

            {/* Upper Guard Branch Wire */}
            <path
              d="M 162 144 C 202 144, 206 54, 248 54 L 538 54"
              fill="none"
              stroke="rgba(255,255,255,0.14)"
              strokeWidth="1.5"
              strokeDasharray="4 4"
            />

            {/* Primary UI Render Spine (Drawn Behind Nodes) */}
            <path
              id="oxidir-spine"
              d="M 162 158 L 896 158"
              fill="none"
              stroke="rgba(255,255,255,0.18)"
              strokeWidth="1.75"
            />

            {/* Lower Off-Thread Worker Wires (Drawn Behind Nodes) */}
            <use
              href="#wire-scanner"
              stroke="rgba(255,255,255,0.12)"
              strokeWidth="1.35"
            />
            <use
              href="#wire-cache"
              stroke="rgba(255,255,255,0.12)"
              strokeWidth="1.35"
            />
            <use
              href="#wire-ops"
              stroke="rgba(255,255,255,0.12)"
              strokeWidth="1.35"
            />
            <use
              href="#wire-thumbs"
              stroke="rgba(255,255,255,0.12)"
              strokeWidth="1.35"
            />

            {/* Pixel-Exact Packet Animations Along SVG Paths */}
            {!reduceMotion && (
              <>
                <circle r="3.2" fill="#7CE4FF" opacity="0" filter="url(#oxidir-ice-glow)">
                  <animateMotion dur="2.6s" repeatCount="indefinite">
                    <mpath href="#oxidir-spine-flow" />
                  </animateMotion>
                  <animate
                    attributeName="opacity"
                    values="0;1;1;0"
                    keyTimes="0;0.1;0.9;1"
                    dur="2.6s"
                    repeatCount="indefinite"
                  />
                </circle>

                {WORKER_FEEDER_PACKETS.map((packet) => (
                  <circle
                    key={packet.wireId}
                    r="2.4"
                    fill={packet.fill}
                    opacity="0"
                  >
                    <animateMotion
                      dur="2.2s"
                      begin={packet.begin}
                      repeatCount="indefinite"
                    >
                      <mpath href={`#${packet.wireId}`} />
                    </animateMotion>
                    <animate
                      attributeName="opacity"
                      values="0;0.9;0.9;0"
                      keyTimes="0;0.15;0.85;1"
                      dur="2.2s"
                      begin={packet.begin}
                      repeatCount="indefinite"
                    />
                  </circle>
                ))}
              </>
            )}

            {/* 10 Interactive SVG Process-Tree Nodes */}
            {SVG_NODES.map((placement) => {
              const metaIdx = THREAD_MAP_NODES.findIndex(
                (n) => n.id === placement.id,
              );
              const meta = THREAD_MAP_NODES[metaIdx];
              const isSelected = selectedId === placement.id;
              const isMainOrRoot =
                meta.lane === 'main' || meta.lane === 'root';

              return (
                <g
                  key={placement.id}
                  ref={(el) => {
                    svgTabRefs.current[placement.id] = el;
                  }}
                  role="tab"
                  id={`arch-svg-tab-${placement.id}`}
                  aria-selected={isSelected}
                  aria-controls="arch-inspector"
                  tabIndex={isSelected ? 0 : -1}
                  onClick={() => setSelectedId(placement.id)}
                  onKeyDown={(e) => handleSvgKeyDown(e, metaIdx, placement.id)}
                  className="cursor-pointer focus-visible:outline-none"
                >
                  <rect
                    x={placement.x}
                    y={placement.y}
                    width={placement.w}
                    height={placement.h}
                    rx={12}
                    fill={isSelected ? '#151A22' : '#0E1117'}
                    stroke={
                      isSelected
                        ? 'rgba(124, 228, 255, 0.65)'
                        : 'rgba(255, 255, 255, 0.11)'
                    }
                    strokeWidth={isSelected ? 1.5 : 1}
                  />

                  {isSelected && (
                    <motion.rect
                      layoutId="arch-svg-ring"
                      x={placement.x - 3}
                      y={placement.y - 3}
                      width={placement.w + 6}
                      height={placement.h + 6}
                      rx={14}
                      fill="none"
                      stroke="rgba(124, 228, 255, 0.4)"
                      strokeWidth="1.35"
                      transition={reduceMotion ? REDUCED_INSTANT : SPRING_SNAP}
                    />
                  )}

                  <circle
                    cx={placement.x + placement.w - 14}
                    cy={placement.y + 15}
                    r={2.5}
                    fill={
                      isSelected
                        ? isMainOrRoot
                          ? '#34D399'
                          : '#7CE4FF'
                        : 'rgba(255, 255, 255, 0.18)'
                    }
                  />

                  <text
                    x={placement.x + 12}
                    y={placement.y + 23}
                    fill={isSelected ? '#F4F6FB' : '#E2E6EE'}
                    fontSize="12.5"
                    fontWeight="600"
                    fontFamily="Geist, system-ui, sans-serif"
                  >
                    {meta.title}
                  </text>
                  <text
                    x={placement.x + 12}
                    y={placement.y + 41}
                    fill={isSelected ? '#9EA6B5' : '#7C8596'}
                    fontSize="9.2"
                    fontFamily="JetBrains Mono, ui-monospace, monospace"
                  >
                    {meta.sublabel}
                  </text>
                </g>
              );
            })}
          </svg>
        </div>

        {/* Mobile Compact Node Selector (Hidden on Desktop) */}
        <div
          role="tablist"
          aria-label="OxiDIR process architecture modules"
          className="grid grid-cols-2 gap-2 md:hidden"
        >
          {THREAD_MAP_NODES.map((node, idx) => {
            const selected = selectedId === node.id;
            return (
              <button
                key={node.id}
                ref={(el) => {
                  mobileTabRefs.current[node.id] = el;
                }}
                type="button"
                role="tab"
                id={`arch-mobile-tab-${node.id}`}
                aria-selected={selected}
                aria-controls="arch-inspector"
                tabIndex={selected ? 0 : -1}
                onClick={() => setSelectedId(node.id)}
                onKeyDown={(e) => handleMobileKeyDown(e, idx)}
                className={`relative flex flex-col items-start overflow-hidden rounded-xl border p-3 text-left transition-colors duration-150 motion-safe:active:scale-[0.98] ${
                  selected
                    ? 'border-[#7CE4FF]/55 bg-[#7CE4FF]/[0.07]'
                    : 'border-white/[0.08] bg-[#0D0F13] hover:border-white/20'
                }`}
              >
                <span className="text-xs font-semibold text-[#F4F6FB]">
                  {node.title}
                </span>
                <span className="mt-0.5 font-mono-tabular text-[10px] text-[#7C8596]">
                  {node.sublabel}
                </span>
              </button>
            );
          })}
        </div>

        {/* Unified Live Module Inspector Panel */}
        <div
          id="arch-inspector"
          role="tabpanel"
          aria-labelledby={`arch-svg-tab-${activeNode.id}`}
          aria-live="polite"
          tabIndex={0}
          className="mt-4 rounded-2xl border border-white/[0.08] bg-[#0D0F13] p-5 focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-white/35 sm:p-6"
        >
          <AnimatePresence mode="wait" initial={false}>
            <motion.div
              key={activeNode.id}
              initial={reduceMotion ? { opacity: 0 } : { opacity: 0, y: 6 }}
              animate={{ opacity: 1, y: 0 }}
              exit={reduceMotion ? { opacity: 0 } : { opacity: 0, y: -4 }}
              transition={reduceMotion ? REDUCED_INSTANT : INSPECTOR_TRANSITION}
            >
              <div className="flex flex-col justify-between gap-3 border-b border-white/[0.07] pb-4 sm:flex-row sm:items-center">
                <div className="flex flex-wrap items-center gap-2.5">
                  <span
                    className={`font-mono-tabular rounded-full border px-2.5 py-0.5 text-[11px] font-semibold ${
                      activeNode.lane === 'main' || activeNode.lane === 'root'
                        ? 'border-[#34D399]/30 bg-[#34D399]/10 text-[#34D399]'
                        : activeNode.lane === 'guard'
                          ? 'border-white/15 bg-white/[0.05] text-[#EAEFF6]'
                          : 'border-[#7CE4FF]/30 bg-[#7CE4FF]/10 text-[#7CE4FF]'
                    }`}
                  >
                    {activeNode.laneBadge}
                  </span>
                  <h3 className="text-lg font-semibold tracking-[-0.02em] text-[#F4F6FB]">
                    {activeNode.title}
                  </h3>
                </div>

                <div className="flex flex-wrap gap-1.5">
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

              <p className="mt-4 text-sm leading-relaxed text-[#9EA6B5]">
                {activeNode.description}
              </p>

              <div className="mt-4 flex flex-wrap gap-1.5">
                {activeNode.primitives.map((prim) => (
                  <span
                    key={prim}
                    className="font-mono-tabular rounded-lg border border-white/[0.06] bg-white/[0.03] px-2.5 py-1 text-[11px] text-[#9EA6B5]"
                  >
                    {prim}
                  </span>
                ))}
              </div>

              <div className="mt-5 flex items-start gap-2.5 rounded-xl border border-[#34D399]/20 bg-[#34D399]/[0.06] px-4 py-3">
                <ShieldCheck className="mt-0.5 h-4 w-4 shrink-0 text-[#34D399]" />
                <p className="text-xs leading-relaxed text-[#C7D2DE]">
                  <span className="font-semibold text-[#34D399]">
                    Never-Freeze Guarantee:
                  </span>{' '}
                  {activeNode.guarantee}
                </p>
              </div>
            </motion.div>
          </AnimatePresence>
        </div>
      </div>
    </section>
  );
}
