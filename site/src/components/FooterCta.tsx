import { motion, useReducedMotion } from 'motion/react';
import { Download } from 'lucide-react';
import { OXIDIR_META } from '../data/oxidirData';
import { SPRING_EMBLEM } from '../lib/motionTokens';

export function FooterCta() {
  const reduceMotion = useReducedMotion();

  return (
    <footer id="download" className="border-t border-white/[0.07] pb-12 pt-20 sm:pt-24">
      <div className="mx-auto max-w-5xl px-4">
        <div className="flex flex-col items-center text-center">
          <motion.img
            src="/brand/oxidir-logo.png"
            alt="OxiDIR"
            width={64}
            height={64}
            whileHover={reduceMotion ? undefined : { rotate: -4, scale: 1.04 }}
            transition={SPRING_EMBLEM}
            className="mb-5 h-16 w-16 select-none object-contain drop-shadow-[0_14px_34px_rgba(0,0,0,0.65)]"
          />

          <h2 className="text-2xl font-bold tracking-[-0.03em] text-[#F4F6FB] sm:text-4xl">
            Run OxiDIR on Windows.
          </h2>
          <p className="mt-2.5 max-w-md text-sm text-[#9EA6B5]">
            Single <code className="font-mono-tabular text-[#F4F6FB]">OxiDIR.exe</code> —{' '}
            <code className="font-mono-tabular text-[#F4F6FB]">{OXIDIR_META.exeSizeLabel}</code>{' '}
            pure Rust, <code className="font-mono-tabular text-[#F4F6FB]">0</code> child
            processes, and Recycle-Bin-only safety.
          </p>

          <div className="mt-8 flex flex-col items-center">
            <a
              href={OXIDIR_META.downloadHref}
              download={OXIDIR_META.downloadFilename}
              className="inline-flex min-h-[44px] items-center gap-2 rounded-full bg-[#EAEFF6] px-5 py-2.5 text-sm font-semibold text-[#08090B] shadow-[0_12px_32px_rgba(0,0,0,0.65)] motion-safe:transition-colors motion-safe:duration-150 hover:bg-white motion-safe:active:scale-[0.98]"
            >
              <Download className="h-4 w-4 stroke-[2.3]" />
              <span>Download OxiDIR.exe</span>
            </a>

            <p className="mt-3.5 text-xs text-[#7C8596]">
              {OXIDIR_META.version} · {OXIDIR_META.exeSizeLabel} · {OXIDIR_META.license} —{' '}
              <a
                href={OXIDIR_META.releasesHref}
                target="_blank"
                rel="noopener noreferrer"
                className="text-[#9EA6B5] underline decoration-white/20 underline-offset-2 transition-colors hover:text-[#F4F6FB]"
              >
                Releases &amp; SHA-256
              </a>
              .
            </p>
          </div>
        </div>

        <div className="mt-16 flex flex-col items-center justify-between gap-2 border-t border-white/[0.07] pt-6 text-xs text-[#7C8596] sm:flex-row">
          <div className="flex items-center gap-2 text-[#9EA6B5]">
            <img
              src="/brand/oxidir-logo.png"
              alt=""
              width={18}
              height={18}
              className="h-[18px] w-[18px] object-contain"
            />
            <span className="font-medium text-[#F4F6FB]">OxiDIR</span>
            <span>· Built for Windows 10/11 x64</span>
          </div>

          <div className="flex flex-wrap items-center justify-center gap-3 text-[#9EA6B5]">
            <a
              href={OXIDIR_META.releasesHref}
              target="_blank"
              rel="noopener noreferrer"
              className="transition-colors duration-150 hover:text-[#F4F6FB]"
            >
              Releases &amp; SHA-256
            </a>
            <span aria-hidden="true" className="text-[#7C8596]">
              ·
            </span>
            <a
              href={OXIDIR_META.repoHref}
              target="_blank"
              rel="noopener noreferrer"
              className="transition-colors duration-150 hover:text-[#F4F6FB]"
            >
              Source
            </a>
            <span aria-hidden="true" className="text-[#7C8596]">
              ·
            </span>
            <a
              href={OXIDIR_META.privacyHref}
              target="_blank"
              rel="noopener noreferrer"
              className="transition-colors duration-150 hover:text-[#F4F6FB]"
            >
              Privacy
            </a>
            <span aria-hidden="true" className="text-[#7C8596]">
              ·
            </span>
            <a
              href={OXIDIR_META.licenseHref}
              target="_blank"
              rel="noopener noreferrer"
              className="transition-colors duration-150 hover:text-[#F4F6FB]"
            >
              {OXIDIR_META.license}
            </a>
            <span aria-hidden="true" className="text-[#7C8596]">
              ·
            </span>
            <span className="text-[#7C8596]">© 2026 OxiDIR</span>
          </div>
        </div>
      </div>
    </footer>
  );
}
