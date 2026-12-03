import { useState } from 'react';
import {
  FileCode2,
  Folder,
  Lock,
  Palette,
  RefreshCw,
  ShieldCheck,
  Terminal,
  Trash2,
} from 'lucide-react';
import {
  OXIDIR_THEMES,
  POWER_TOOLS,
  UPDATER_ALLOWLIST,
  type OxiThemeId,
} from '../data/oxidirData';

export function FeatureCraft() {
  const [themeId, setThemeId] = useState<OxiThemeId>('obsidian');
  const activeTheme =
    OXIDIR_THEMES.find((t) => t.id === themeId) ?? OXIDIR_THEMES[0];

  return (
    <section id="craft" className="border-t border-white/[0.08] py-20 sm:py-24">
      <div className="mx-auto max-w-5xl px-4 sm:px-6">
        <div className="mb-10 max-w-2xl">
          <h2 className="text-2xl font-bold tracking-[-0.03em] text-[#F4F6FB] sm:text-4xl">
            Crafted down to the Win32 handle.
          </h2>
          <p className="mt-2 text-sm text-[#9EA6B5]">
            Dual-pane GPUI ergonomics, built-in power utilities, Recycle-Bin-only delete safety, and a fail-closed atomic NTFS updater.
          </p>
        </div>

        {/* 2x2 Open-Canvas Hairline Bento Grid */}
        <div className="grid grid-cols-1 border-y border-white/[0.08] md:grid-cols-2">
          {/* Card 1: Workspace & Live Themes */}
          <div className="border-b border-white/[0.08] py-8 md:border-r md:pr-8">
            <div className="flex items-center justify-between gap-2">
              <h3 className="text-base font-semibold text-[#F4F6FB]">
                Workspace &amp; Live Themes
              </h3>
              <Palette className="h-4 w-4 text-[#7CE4FF]" />
            </div>
            <p className="mt-1.5 text-xs leading-relaxed text-[#9EA6B5]">
              Dual-Pane Split View (<kbd className="kbd-cap">F3</kbd>), multi-tab browsing, 3×2 Quick Access + Favorites, and 4 live themes &amp; fonts.
            </p>

            {/* Theme Swatch Selector */}
            <div
              role="group"
              aria-label="Preview OxiDIR themes"
              className="mt-5 flex flex-wrap gap-1.5"
            >
              {OXIDIR_THEMES.map((theme) => {
                const active = theme.id === themeId;
                return (
                  <button
                    key={theme.id}
                    type="button"
                    aria-pressed={active}
                    onClick={() => setThemeId(theme.id)}
                    className={`inline-flex min-h-[36px] items-center gap-2 rounded-full px-3 text-xs font-medium transition-colors duration-150 motion-safe:active:scale-[0.97] ${
                      active
                        ? 'bg-[#EAEFF6] text-[#08090B]'
                        : 'border border-white/10 bg-[#0D0F13] text-[#9EA6B5] hover:text-[#F4F6FB]'
                    }`}
                  >
                    <span
                      className={`h-2.5 w-2.5 rounded-full border ${
                        active ? 'border-black/25' : 'border-white/25'
                      }`}
                      style={{ backgroundColor: theme.listBg }}
                    />
                    <span>{theme.name}</span>
                  </button>
                );
              })}
            </div>

            {/* Interactive Live Mini-Swatch Explorer Preview */}
            <div
              className="mt-4 overflow-hidden rounded-xl border p-3 transition-colors duration-150"
              style={{
                backgroundColor: activeTheme.rootBg,
                borderColor: activeTheme.border,
                color: activeTheme.textPrimary,
              }}
            >
              {/* Mini Titlebar */}
              <div
                className="flex items-center justify-between border-b pb-2 text-[11px]"
                style={{ borderColor: activeTheme.border }}
              >
                <div className="flex items-center gap-2">
                  <span
                    className="rounded-md px-2 py-0.5 font-medium"
                    style={{
                      backgroundColor: activeTheme.selectedBg,
                      color: activeTheme.textPrimary,
                    }}
                  >
                    D:\Projects\OxiDIR
                  </span>
                  <span style={{ color: activeTheme.textMuted }}>
                    F3 Split
                  </span>
                </div>
                <span
                  className="font-mono-tabular rounded px-1.5 py-0.5 text-[10px] font-semibold"
                  style={{
                    backgroundColor: activeTheme.ctaBg,
                    color: activeTheme.ctaText,
                  }}
                >
                  {activeTheme.windowMode}
                </span>
              </div>

              {/* Mini Dual-Pane Body */}
              <div className="mt-2.5 grid grid-cols-[110px_1fr] gap-2.5">
                <div
                  className="rounded-lg border p-2 text-[10px]"
                  style={{
                    backgroundColor: activeTheme.panelBg,
                    borderColor: activeTheme.border,
                  }}
                >
                  <span
                    className="block font-semibold uppercase tracking-wider text-[9px]"
                    style={{ color: activeTheme.textMuted }}
                  >
                    Quick Access
                  </span>
                  <div className="mt-1.5 space-y-1">
                    <div
                      className="rounded px-1.5 py-0.5 font-medium"
                      style={{ backgroundColor: activeTheme.selectedBg }}
                    >
                      Projects
                    </div>
                    <div className="px-1.5 py-0.5" style={{ color: activeTheme.textMuted }}>
                      Downloads
                    </div>
                    <div className="px-1.5 py-0.5" style={{ color: activeTheme.textMuted }}>
                      Recycle Bin
                    </div>
                  </div>
                </div>

                <div
                  className="rounded-lg border p-2 text-[11px]"
                  style={{
                    backgroundColor: activeTheme.listBg,
                    borderColor: activeTheme.border,
                  }}
                >
                  <div
                    className="flex items-center justify-between rounded px-2 py-1 font-medium"
                    style={{ backgroundColor: activeTheme.selectedBg }}
                  >
                    <span className="flex items-center gap-1.5">
                      <Folder className="h-3 w-3" style={{ color: activeTheme.accent }} />
                      <span>src</span>
                    </span>
                    <span className="font-mono-tabular text-[10px]" style={{ color: activeTheme.textMuted }}>
                      32 items
                    </span>
                  </div>
                  <div className="mt-1 flex items-center justify-between px-2 py-1">
                    <span className="flex items-center gap-1.5">
                      <FileCode2 className="h-3 w-3" style={{ color: activeTheme.textMuted }} />
                      <span>Cargo.toml</span>
                    </span>
                    <span className="font-mono-tabular text-[10px]" style={{ color: activeTheme.textMuted }}>
                      2.4 KB
                    </span>
                  </div>
                </div>
              </div>

              {/* Token Bar */}
              <div
                className="mt-2.5 flex items-center justify-between border-t pt-2 text-[10px]"
                style={{ borderColor: activeTheme.border, color: activeTheme.textMuted }}
              >
                <span className="font-mono-tabular">{activeTheme.tokensLabel}</span>
                <div className="flex items-center gap-1.5">
                  <span
                    className="h-2.5 w-2.5 rounded-full border border-white/20"
                    style={{ backgroundColor: activeTheme.listBg }}
                    title="List Background"
                  />
                  <span
                    className="h-2.5 w-2.5 rounded-full border border-white/20"
                    style={{ backgroundColor: activeTheme.elevatedBg }}
                    title="Surface Elevated"
                  />
                  <span
                    className="h-2.5 w-2.5 rounded-full border border-white/20"
                    style={{ backgroundColor: activeTheme.accent }}
                    title="Accent"
                  />
                </div>
              </div>
            </div>
          </div>

          {/* Card 2: Built-In Power Tools & Shortcuts */}
          <div className="border-b border-white/[0.08] py-8 md:pl-8">
            <div className="flex items-center justify-between gap-2">
              <h3 className="text-base font-semibold text-[#F4F6FB]">
                Built-In Power Tools &amp; Shortcuts
              </h3>
              <Terminal className="h-4 w-4 text-[#58B8FF]" />
            </div>
            <p className="mt-1.5 text-xs leading-relaxed text-[#9EA6B5]">
              Zero plugins required — preview, search, undo, rename, deduplicate, and archive right inside the native binary.
            </p>

            <div className="mt-4 divide-y divide-white/[0.06] rounded-xl border border-white/[0.08] bg-[#0B0D11]">
              {POWER_TOOLS.map((tool) => (
                <div
                  key={tool.name}
                  className="flex items-start justify-between gap-3 px-3.5 py-2.5"
                >
                  <div className="min-w-0">
                    <span className="block text-xs font-semibold text-[#F4F6FB]">
                      {tool.name}
                    </span>
                    <span className="mt-0.5 block text-[11px] leading-snug text-[#7C8596]">
                      {tool.detail}
                    </span>
                  </div>
                  <div className="flex shrink-0 items-center gap-1 pt-0.5">
                    {tool.keys.map((keyLabel) => (
                      <kbd key={keyLabel} className="kbd-cap">
                        {keyLabel}
                      </kbd>
                    ))}
                  </div>
                </div>
              ))}
            </div>

            <div className="mt-3 flex flex-wrap items-center gap-x-3 gap-y-1.5 text-[11px] text-[#7C8596]">
              <span className="inline-flex items-center gap-1">
                <kbd className="kbd-cap">F3</kbd> Split
              </span>
              <span className="inline-flex items-center gap-1">
                <kbd className="kbd-cap">Shift+F10</kbd> Shell Menu
              </span>
              <span className="inline-flex items-center gap-1">
                <kbd className="kbd-cap">Ctrl+T</kbd> Tab
              </span>
              <span className="inline-flex items-center gap-1">
                <kbd className="kbd-cap">Delete</kbd> Recycle Bin
              </span>
            </div>
          </div>

          {/* Card 3: Recycle-Bin-Only Safety */}
          <div className="border-b border-white/[0.08] py-8 md:border-b-0 md:border-r md:pr-8">
            <div className="flex items-center justify-between gap-2">
              <h3 className="text-base font-semibold text-[#F4F6FB]">
                Recycle-Bin-Only Safety
              </h3>
              <Trash2 className="h-4 w-4 text-[#34D399]" />
            </div>
            <p className="mt-1.5 text-xs leading-relaxed text-[#9EA6B5]">
              Every OxiDIR Delete action routes exclusively through the Windows Recycle Bin, refusing silent permanent deletion.
            </p>

            <div className="mt-5 space-y-3 rounded-xl border border-white/[0.08] bg-[#0B0D11] p-4">
              <div className="flex items-start gap-2.5">
                <ShieldCheck className="mt-0.5 h-4 w-4 shrink-0 text-[#34D399]" />
                <div className="text-xs leading-relaxed text-[#9EA6B5]">
                  <span className="font-semibold text-[#F4F6FB]">
                    IFileOperation + FOF_ALLOWUNDO:
                  </span>{' '}
                  Toolbar Delete, <kbd className="kbd-cap">Delete</kbd> key, right-click Delete, Drag-to-Recycle-Bin, Duplicate Finder deletion, and{' '}
                  <kbd className="kbd-cap">Ctrl+Z</kbd> undo all move items to the Recycle Bin unless you explicitly confirm{' '}
                  <span className="font-medium text-[#F4F6FB]">Empty Recycle Bin</span>.
                </div>
              </div>

              <div className="border-t border-white/[0.07] pt-3 text-xs leading-relaxed text-[#9EA6B5]">
                <span className="font-mono-tabular text-[11px] font-semibold text-[#7CE4FF]">
                  $I / $R Native Restore:
                </span>{' '}
                Browse deleted files inside OxiDIR and restore them directly to their original NTFS paths.
              </div>

              <div className="border-t border-white/[0.07] pt-3 text-[11px] leading-relaxed text-[#7C8596]">
                Note: Commands invoked inside Windows&apos; native{' '}
                <span className="text-[#9EA6B5]">&ldquo;Show more options&rdquo;</span> (
                <kbd className="kbd-cap">Shift+F10</kbd>) shell context menu behave as in Windows File Explorer.
              </div>
            </div>
          </div>

          {/* Card 4: Fail-Closed Atomic NTFS Updater & Privacy */}
          <div className="py-8 md:pl-8">
            <div className="flex items-center justify-between gap-2">
              <h3 className="text-base font-semibold text-[#F4F6FB]">
                Fail-Closed Atomic NTFS Updater
              </h3>
              <RefreshCw className="h-4 w-4 text-[#7CE4FF]" />
            </div>
            <p className="mt-1.5 text-xs leading-relaxed text-[#9EA6B5]">
              100% local and zero telemetry. Network traffic is strictly limited to an optional, toggleable startup check and on-demand updates.
            </p>

            <div className="mt-5 space-y-3 rounded-xl border border-white/[0.08] bg-[#0B0D11] p-4">
              <div className="flex items-start gap-2.5">
                <Lock className="mt-0.5 h-4 w-4 shrink-0 text-[#7CE4FF]" />
                <div className="text-xs leading-relaxed text-[#9EA6B5]">
                  <span className="font-semibold text-[#F4F6FB]">
                    WinHTTP TLS 1.2+ &amp; SHA-256 + PE Check:
                  </span>{' '}
                  Manual per-hop redirect validation against a strict GitHub host allowlist; stages the download first, then verifies its SHA-256 (GitHub release asset digest or{' '}
                  <code className="font-mono-tabular text-[#F4F6FB]">SHA256SUMS.txt</code>) and PE headers before replacing.
                </div>
              </div>

              <div className="border-t border-white/[0.07] pt-3 text-xs leading-relaxed text-[#9EA6B5]">
                <span className="font-semibold text-[#F4F6FB]">
                  Single-Syscall NTFS Swap:
                </span>{' '}
                Replaces <code className="font-mono-tabular text-[#F4F6FB]">OxiDIR.exe</code> via{' '}
                <code className="font-mono-tabular text-[#7CE4FF]">CreateHardLinkW</code> +{' '}
                <code className="font-mono-tabular text-[#7CE4FF]">FileRenameInfoEx</code> POSIX replace with readiness handshake and automatic rollback.
              </div>

              <div className="border-t border-white/[0.07] pt-3">
                <span className="block text-[10px] font-semibold uppercase tracking-wider text-[#7C8596]">
                  Strict GitHub Endpoint Allowlist
                </span>
                <div className="mt-1.5 flex flex-wrap gap-1.5">
                  {UPDATER_ALLOWLIST.map((host) => (
                    <span
                      key={host}
                      className="font-mono-tabular rounded-md border border-white/[0.08] bg-[#08090B] px-2 py-0.5 text-[10px] text-[#9EA6B5]"
                    >
                      {host}
                    </span>
                  ))}
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}
