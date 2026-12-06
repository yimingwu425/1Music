import { Download, Heart, Search, Settings } from 'lucide-react';
import type { NavTab } from '../store/useAppStore';
import type { TranslationKey } from '../i18n';

interface SidebarProps {
  tab: NavTab;
  onSelect: (tab: NavTab) => void;
  activeDownloads: number;
  savedCount: number;
  t: (key: TranslationKey) => string;
}

export function Sidebar({ tab, onSelect, activeDownloads, savedCount, t }: SidebarProps) {
  const items: Array<{
    id: NavTab;
    label: string;
    icon: typeof Search;
    badge?: number;
  }> = [
    { id: 'search', label: t('nav.search'), icon: Search },
    { id: 'downloads', label: t('nav.downloads'), icon: Download, badge: activeDownloads || undefined },
    { id: 'saved', label: t('nav.saved'), icon: Heart, badge: savedCount || undefined },
    { id: 'settings', label: t('nav.settings'), icon: Settings },
  ];

  return (
    <aside className="sidebar" aria-label="Primary navigation">
      <div className="brand-row">
        <img src="/icon.svg" alt="1Music" className="brand-mark" />
        <span className="brand-name">1Music</span>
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
