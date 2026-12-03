import { motion, useReducedMotion } from 'motion/react';
import { Download, Github } from 'lucide-react';
import { OXIDIR_META } from '../data/oxidirData';
import { EASE_OUT_STRONG, SPRING_EMBLEM } from '../lib/motionTokens';

export function HeroStage() {
  const prefersReduced = useReducedMotion() ?? false;

  return (
    <section
      id="top"
      className="relative mx-auto max-w-6xl px-4 pb-24 pt-32 sm:px-6 sm:pb-28 sm:pt-36"
    >
      <div className="mx-auto max-w-3xl text-center">
        <motion.div
          initial={prefersReduced ? { opacity: 0 } : { opacity: 0, y: 10 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: 0.36, ease: EASE_OUT_STRONG }}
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
          initial={prefersReduced ? { opacity: 0 } : { opacity: 0, y: 12 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{
            duration: 0.4,
            delay: prefersReduced ? 0 : 0.04,
            ease: EASE_OUT_STRONG,
          }}
          className="text-balance font-bold leading-[0.98] tracking-[-0.035em] text-[#F4F6FB]"
          style={{ fontSize: 'clamp(2.55rem, 6vw, 4.95rem)' }}
        >
          Never-freeze file explorer for Windows.
        </motion.h1>

        <motion.p
          initial={prefersReduced ? { opacity: 0 } : { opacity: 0, y: 8 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{
            duration: 0.38,
            delay: prefersReduced ? 0 : 0.08,
            ease: EASE_OUT_STRONG,
          }}
          className="mx-auto mt-5 max-w-xl text-[15px] leading-relaxed text-[#9EA6B5] sm:text-[16px]"
        >
          Pure Rust on Zed GPUI 0.2.2 and direct Win32 APIs. Single {OXIDIR_META.exeSizeLabel}{' '}
          executable with no Electron, WebView2, or .NET.
        </motion.p>

        <motion.div
          initial={prefersReduced ? { opacity: 0 } : { opacity: 0, y: 8 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{
            duration: 0.38,
            delay: prefersReduced ? 0 : 0.12,
            ease: EASE_OUT_STRONG,
          }}
          className="mt-8 flex flex-col items-center gap-3.5"
        >
          <div className="flex flex-wrap items-center justify-center gap-2.5">
            <a
              href={OXIDIR_META.downloadHref}
              download={OXIDIR_META.downloadFilename}
              className="inline-flex min-h-[44px] items-center gap-2 rounded-full bg-[#EAEFF6] px-5 py-2.5 text-sm font-semibold text-[#08090B] shadow-[0_10px_30px_rgba(234,239,246,0.14)] transition-[background-color] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:bg-white motion-safe:transition-[background-color,transform] motion-safe:active:scale-[0.97]"
            >
              <Download className="h-4 w-4 stroke-[2.3]" />
              <span>Download for Windows</span>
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

          <span className="font-mono-tabular text-[11px] text-[#7C8596]">
            Windows 10/11 x64 · {OXIDIR_META.version} · {OXIDIR_META.exeSizeLabel} ·{' '}
            {OXIDIR_META.license}
          </span>
        </motion.div>
      </div>
    </section>
  );
}
