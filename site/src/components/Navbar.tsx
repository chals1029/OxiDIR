import { useEffect, useState } from 'react';
import { Download, Github } from 'lucide-react';
import { OXIDIR_META } from '../data/oxidirData';

const NAV_LINKS = [
  { href: '#speed', label: 'Speed' },
  { href: '#architecture', label: 'Architecture' },
  { href: '#craft', label: 'Craft' },
] as const;

export function Navbar() {
  const [scrolled, setScrolled] = useState(false);

  useEffect(() => {
    const onScroll = () => {
      setScrolled(window.scrollY >= 24);
    };
    onScroll();
    window.addEventListener('scroll', onScroll, { passive: true });
    return () => window.removeEventListener('scroll', onScroll);
  }, []);

  return (
    <header
      className={`fixed inset-x-0 top-0 z-50 border-b transition-[background-color,border-color] duration-[180ms] ease-[cubic-bezier(0.23,1,0.32,1)] ${
        scrolled
          ? 'border-white/[0.08] bg-[rgba(12,13,17,0.82)] backdrop-blur-md'
          : 'border-transparent bg-transparent'
      }`}
    >
      <a
        href="#speed"
        className="sr-only focus:not-sr-only focus:fixed focus:left-4 focus:top-4 focus:z-[60] focus:rounded-full focus:bg-[#EAEFF6] focus:px-4 focus:py-2 focus:text-xs focus:font-semibold focus:text-[#08090B]"
      >
        Skip to content
      </a>

      <nav
        aria-label="Primary Navigation"
        className="mx-auto flex h-16 max-w-6xl items-center justify-between gap-3 px-4 sm:px-6"
      >
        <a
          href="#top"
          className="flex shrink-0 items-center gap-2.5 rounded-lg py-1 text-[15px] font-bold tracking-tight text-[#F4F6FB] transition-opacity duration-150 hover:opacity-90"
        >
          <img
            src="/brand/oxidir-logo.png"
            alt="OxiDIR"
            width={30}
            height={30}
            className="h-[30px] w-[30px] object-contain"
          />
          <span>OxiDIR</span>
        </a>

        <div className="hidden items-center gap-1 md:flex">
          {NAV_LINKS.map((link) => (
            <a
              key={link.href}
              href={link.href}
              className="rounded-full px-3.5 py-1.5 text-[13px] font-medium text-[#9EA6B5] transition-colors duration-150 hover:bg-white/[0.06] hover:text-[#F4F6FB]"
            >
              {link.label}
            </a>
          ))}
          <a
            href={OXIDIR_META.repoHref}
            target="_blank"
            rel="noopener noreferrer"
            className="rounded-full px-3.5 py-1.5 text-[13px] font-medium text-[#9EA6B5] transition-colors duration-150 hover:bg-white/[0.06] hover:text-[#F4F6FB]"
          >
            GitHub
          </a>
        </div>

        <div className="flex shrink-0 items-center gap-2">
          <a
            href={OXIDIR_META.repoHref}
            target="_blank"
            rel="noopener noreferrer"
            aria-label="View OxiDIR on GitHub"
            title="GitHub"
            className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-full border border-white/10 bg-white/[0.04] text-[#9EA6B5] transition-colors duration-150 hover:border-white/20 hover:bg-white/[0.08] hover:text-[#F4F6FB] md:hidden"
          >
            <Github className="h-4 w-4" />
            <span className="sr-only">GitHub</span>
          </a>

          <a
            href={OXIDIR_META.downloadHref}
            download={OXIDIR_META.downloadFilename}
            className="inline-flex shrink-0 items-center gap-1.5 rounded-full bg-[#EAEFF6] px-3.5 py-1.5 text-xs font-semibold text-[#08090B] shadow-[0_6px_20px_rgba(0,0,0,0.35)] transition-[background-color] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:bg-white motion-safe:transition-[background-color,transform] motion-safe:active:scale-[0.97]"
          >
            <Download className="h-3.5 w-3.5 shrink-0 stroke-[2.2]" />
            <span className="whitespace-nowrap">Download</span>
          </a>
        </div>
      </nav>
    </header>
  );
}
