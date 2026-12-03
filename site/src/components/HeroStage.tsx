import { useEffect, useRef, useState, type PointerEvent } from 'react';
import {
  motion,
  useMotionTemplate,
  useMotionValue,
  useReducedMotion,
  useSpring,
} from 'motion/react';
import { Download, Github } from 'lucide-react';
import { OXIDIR_META } from '../data/oxidirData';
import {
  EASE_OUT_STRONG,
  REDUCED_INSTANT,
  SPRING_EMBLEM,
  SPRING_SPOTLIGHT,
} from '../lib/motionTokens';

export function HeroStage() {
  const prefersReduced = useReducedMotion() ?? false;
  const sectionRef = useRef<HTMLElement | null>(null);
  const [finePointer, setFinePointer] = useState(false);
  const [spotVisible, setSpotVisible] = useState(false);

  const rawX = useMotionValue(0);
  const rawY = useMotionValue(0);
  const spotX = useSpring(rawX, SPRING_SPOTLIGHT);
  const spotY = useSpring(rawY, SPRING_SPOTLIGHT);
  const spotTransform = useMotionTemplate`translate3d(${spotX}px, ${spotY}px, 0)`;

  useEffect(() => {
    const mq = window.matchMedia('(hover: hover) and (pointer: fine)');
    const sync = () => setFinePointer(mq.matches);
    sync();
    mq.addEventListener('change', sync);
    return () => mq.removeEventListener('change', sync);
  }, []);

  const enableSpotlight = finePointer && !prefersReduced;

  const handlePointerMove = (e: PointerEvent<HTMLElement>) => {
    if (!enableSpotlight || e.pointerType !== 'mouse') return;
    const rect = sectionRef.current?.getBoundingClientRect();
    if (!rect) return;
    rawX.set(e.clientX - rect.left);
    rawY.set(e.clientY - rect.top);
    if (!spotVisible) setSpotVisible(true);
  };

  return (
    <section
      ref={sectionRef}
      id="top"
      onPointerMove={handlePointerMove}
      onPointerLeave={() => setSpotVisible(false)}
      className="relative mx-auto max-w-6xl overflow-hidden px-4 pb-24 pt-32 sm:px-6 sm:pb-28 sm:pt-36"
    >
      {enableSpotlight && (
        <motion.div
          aria-hidden="true"
          style={{
            transform: spotTransform,
            background:
              'radial-gradient(circle, rgba(124,228,255,0.09) 0%, rgba(88,184,255,0.04) 36%, transparent 70%)',
          }}
          className={`pointer-events-none absolute -left-[260px] -top-[260px] h-[520px] w-[520px] rounded-full transition-opacity duration-300 ${
            spotVisible ? 'opacity-100' : 'opacity-0'
          }`}
        />
      )}

      <div className="relative z-10 mx-auto max-w-3xl text-center">
        <motion.div
          initial={prefersReduced ? { opacity: 0 } : { opacity: 0, scale: 0.92, y: 10 }}
          animate={{ opacity: 1, scale: 1, y: 0 }}
          transition={prefersReduced ? REDUCED_INSTANT : SPRING_EMBLEM}
          className="mb-6 flex justify-center"
        >
          <motion.img
            src="/brand/oxidir-logo.png"
            alt="OxiDIR emblem"
            width={68}
            height={68}
            whileHover={prefersReduced ? undefined : { rotate: -5, scale: 1.05 }}
            transition={SPRING_EMBLEM}
            className="h-[68px] w-[68px] object-contain drop-shadow-[0_14px_34px_rgba(0,0,0,0.65)]"
          />
        </motion.div>

        <motion.h1
          initial={
            prefersReduced
              ? { opacity: 0 }
              : { opacity: 0, y: 18, clipPath: 'inset(0 0 100% 0)' }
          }
          animate={
            prefersReduced
              ? { opacity: 1 }
              : { opacity: 1, y: 0, clipPath: 'inset(0 0 0% 0)' }
          }
          transition={
            prefersReduced
              ? REDUCED_INSTANT
              : {
                  duration: 0.52,
                  delay: 0.06,
                  ease: EASE_OUT_STRONG,
                }
          }
          className="text-balance font-bold leading-[0.98] tracking-[-0.035em] text-[#F4F6FB]"
          style={{ fontSize: 'clamp(2.55rem, 6vw, 4.95rem)' }}
        >
          Never-freeze file explorer for Windows.
        </motion.h1>

        <motion.p
          initial={prefersReduced ? { opacity: 0 } : { opacity: 0, y: 10 }}
          animate={{ opacity: 1, y: 0 }}
          transition={
            prefersReduced
              ? REDUCED_INSTANT
              : {
                  duration: 0.42,
                  delay: 0.13,
                  ease: EASE_OUT_STRONG,
                }
          }
          className="mx-auto mt-5 max-w-xl text-[15px] leading-relaxed text-[#9EA6B5] sm:text-[16px]"
        >
          Pure Rust, GPU-accelerated Windows UI, and direct Win32 APIs. Single{' '}
          {OXIDIR_META.exeSizeLabel} executable with no Electron, WebView2, or .NET.
        </motion.p>

        <motion.div
          initial={prefersReduced ? { opacity: 0 } : { opacity: 0, y: 8 }}
          animate={{ opacity: 1, y: 0 }}
          transition={
            prefersReduced
              ? REDUCED_INSTANT
              : {
                  duration: 0.4,
                  delay: 0.18,
                  ease: EASE_OUT_STRONG,
                }
          }
          className="mt-8 flex flex-col items-center gap-3.5"
        >
          <div className="flex flex-wrap items-center justify-center gap-2.5">
            <a
              href={OXIDIR_META.downloadHref}
              download={OXIDIR_META.downloadFilename}
              className="cta-platinum inline-flex min-h-[44px] items-center gap-2 rounded-full bg-[#EAEFF6] px-5 py-2.5 text-sm font-semibold text-[#08090B] shadow-[0_10px_30px_rgba(234,239,246,0.14)] hover:bg-white"
            >
              <span aria-hidden="true" className="cta-sheen" />
              <Download className="relative z-10 h-4 w-4 stroke-[2.3]" />
              <span className="relative z-10">Download for Windows</span>
            </a>

            <a
              href={OXIDIR_META.repoHref}
              target="_blank"
              rel="noopener noreferrer"
              className="inline-flex min-h-[44px] items-center gap-2 rounded-full border border-white/12 bg-white/[0.04] px-4 py-2.5 text-sm font-medium text-[#EAEFF6] transition-colors duration-150 hover:border-white/25 hover:bg-white/[0.08] motion-safe:active:scale-[0.97]"
            >
              <Github className="h-4 w-4" />
              <span>GitHub</span>
            </a>
          </div>

          <motion.span
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            transition={
              prefersReduced
                ? REDUCED_INSTANT
                : {
                    duration: 0.36,
                    delay: 0.21,
                    ease: EASE_OUT_STRONG,
                  }
            }
            className="font-mono-tabular text-[11px] text-[#7C8596]"
          >
            Windows 10/11 x64 · {OXIDIR_META.version} · {OXIDIR_META.exeSizeLabel} ·{' '}
            {OXIDIR_META.license}
          </motion.span>
        </motion.div>
      </div>
    </section>
  );
}
