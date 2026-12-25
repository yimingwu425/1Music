import {
  Compass,
  Download,
  HardDrive,
  Heart,
  Library,
  ListMusic,
  Search,
  Settings,
  TrendingUp,
} from 'lucide-react';
import type { AppMode } from '../api/client';
import type { NavTab } from '../store/useAppStore';
import type { TranslationKey } from '../i18n';
import { ModeSwitcher } from './ModeSwitcher';

interface SidebarProps {
  mode: AppMode;
  tab: NavTab;
  onSelect: (tab: NavTab) => void;
  onSwitchMode: (mode: AppMode) => void;
  activeDownloads: number;
  savedCount: number;
  playlistCount?: number;
  localCount: number;
  connectedAccounts: number;
  liquidGlassEnabled: boolean;
  t: (key: TranslationKey) => string;
}

export function Sidebar({
  mode,
  tab,
  onSelect,
  onSwitchMode,
  activeDownloads,
  savedCount,
  playlistCount = 0,
  localCount,
  connectedAccounts,
  liquidGlassEnabled,
  t,
}: SidebarProps) {
  const localItems: Array<{
    id: NavTab;
    label: string;
    icon: typeof Search;
    badge?: number;
  }> = [
    { id: 'search', label: t('nav.search'), icon: Search },
    { id: 'local', label: t('nav.local'), icon: HardDrive, badge: localCount || undefined },
    { id: 'downloads', label: t('nav.downloads'), icon: Download, badge: activeDownloads || undefined },
    { id: 'saved', label: t('nav.saved'), icon: Heart, badge: savedCount || undefined },
    { id: 'playlists', label: t('nav.playlists'), icon: ListMusic, badge: playlistCount || undefined },
    { id: 'settings', label: t('nav.settings'), icon: Settings },
  ];

  const streamingItems: Array<{
    id: NavTab;
    label: string;
    icon: typeof Search;
    badge?: number;
  }> = [
    { id: 'library', label: t('nav.library'), icon: Library, badge: connectedAccounts || undefined },
    { id: 'discover', label: t('nav.discover'), icon: Compass },
    { id: 'rankings', label: t('nav.rankings'), icon: TrendingUp },
    { id: 'search', label: t('nav.search'), icon: Search },
    { id: 'saved', label: t('nav.saved'), icon: Heart, badge: savedCount || undefined },
    { id: 'playlists', label: t('nav.playlists'), icon: ListMusic, badge: playlistCount || undefined },
    { id: 'settings', label: t('nav.settings'), icon: Settings },
  ];

  const items = mode === 'streaming' ? streamingItems : localItems;

  return (
    <aside className="sidebar" aria-label="Primary navigation">
      <div className="brand-row" data-tauri-drag-region>
        <img src="/icon.svg" alt="1Music" className="brand-mark" data-tauri-drag-region />
        <span className="brand-name" data-tauri-drag-region>
          1Music
        </span>
      </div>

      <div className="sidebar-mode-slot">
        <ModeSwitcher
          mode={mode}
          liquidGlassEnabled={liquidGlassEnabled}
          onChange={onSwitchMode}
          t={t}
        />
      </div>

      <nav className="nav-list">
        {items.map((item) => {
          const Icon = item.icon;
          const isActive = tab === item.id;
          return (
            <button
              key={item.id}
              type="button"
              className={`nav-item${isActive ? ' active' : ''}`}
              aria-current={isActive ? 'page' : undefined}
              onClick={() => onSelect(item.id)}
              data-testid={`nav-${item.id}`}
            >
              <Icon size={17} strokeWidth={1.75} />
              <span className="nav-label">{item.label}</span>
              {item.badge !== undefined && (
                <span className="nav-badge tabular">{item.badge}</span>
              )}
            </button>
          );
        })}
      </nav>
    </aside>
  );
}
