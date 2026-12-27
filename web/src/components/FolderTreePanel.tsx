import React, { useMemo, useState } from 'react';
import { Lang } from '../types';
import { Icon } from './Icons';

export interface FolderTreeNode {
  /** Full normalized path key joined with '/' */
  path: string;
  /** Single segment label displayed at this tree depth */
  name: string;
  /** Direct items residing inside this exact folder */
  directCount: number;
  /** Total target items in this folder and all descendant subfolders */
  totalCount: number;
  children: FolderTreeNode[];
}

/**
 * Splits a folder path (or full file path when stripFileName is true)
 * into clean hierarchical segments across Windows (`\`) and POSIX (`/`) separators.
 */
export function extractFolderSegments(
  folder: string,
  fullPath?: string,
  stripFileName = true
): string[] {
  const rawSource = fullPath && (fullPath.includes('\\') || fullPath.includes('/'))
    ? fullPath
    : folder;

  if (!rawSource) return [];

  const normalized = rawSource.replace(/\\/g, '/').replace(/^\/+|\/+$/g, '');
  if (!normalized) return [];

  let parts = normalized.split('/').filter(Boolean);
  if (stripFileName && fullPath && (fullPath.includes('\\') || fullPath.includes('/')) && parts.length > 1) {
    // Drop the trailing file name (only when fullPath actually contains a path + file)
    parts = parts.slice(0, -1);
  }
  return parts;
}

export function buildFolderTreeKey(
  folder: string,
  fullPath?: string,
  stripFileName = true
): string {
  const segs = extractFolderSegments(folder, fullPath, stripFileName);
  return segs.join('/');
}

/**
 * Returns true if `itemPath` equals `selectedPrefix` or lives inside it.
 */
export function matchesFolderPrefix(itemPath: string, selectedPrefix: string): boolean {
  if (!selectedPrefix || selectedPrefix === '__all__') return true;
  if (itemPath === selectedPrefix) return true;
  return itemPath.startsWith(`${selectedPrefix}/`);
}

function buildTree(paths: string[], unfiledLabel: string): FolderTreeNode[] {
  interface MutableNode {
    path: string;
    name: string;
    directCount: number;
    totalCount: number;
    childMap: Map<string, MutableNode>;
  }

  const rootMap = new Map<string, MutableNode>();

  for (const rawPath of paths) {
    const segs = rawPath ? rawPath.split('/').filter(Boolean) : [unfiledLabel];
    let currentMap = rootMap;
    let accum = '';

    for (let i = 0; i < segs.length; i += 1) {
      const seg = segs[i];
      accum = accum ? `${accum}/${seg}` : seg;
      let node = currentMap.get(seg);
      if (!node) {
        node = {
          path: accum,
          name: seg,
          directCount: 0,
          totalCount: 0,
          childMap: new Map(),
        };
        currentMap.set(seg, node);
      }
      node.totalCount += 1;
      if (i === segs.length - 1) {
        node.directCount += 1;
      }
      currentMap = node.childMap;
    }
  }

  const finalize = (map: Map<string, MutableNode>): FolderTreeNode[] =>
    Array.from(map.values())
      .map((n) => ({
        path: n.path,
        name: n.name,
        directCount: n.directCount,
        totalCount: n.totalCount,
        children: finalize(n.childMap),
      }))
      .sort((a, b) => a.name.localeCompare(b.name));

  // Цепочки папок без своих файлов и с одним потомком сворачиваем в одну строку (как «компактные папки» в редакторах кода),
  // иначе у глубоких путей вида C:\Users\...\Videos дерево уходит вправо и не помещается.
  const compact = (node: FolderTreeNode): FolderTreeNode => {
    let cur = node;
    while (cur.directCount === 0 && cur.children.length === 1) {
      const child = cur.children[0];
      cur = { ...child, name: `${cur.name} / ${child.name}` };
    }
    return { ...cur, children: cur.children.map(compact) };
  };

  return finalize(rootMap).map(compact);
}

function collectBranchPaths(nodes: FolderTreeNode[]): string[] {
  const out: string[] = [];
  for (const n of nodes) {
    if (n.children.length > 0) {
      out.push(n.path);
      out.push(...collectBranchPaths(n.children));
    }
  }
  return out;
}

/** Больше стольких папок с подпапками — дерево открывается свёрнутым. */
const BIG_TREE_BRANCHES = 60;

interface FolderTreePanelProps {
  lang: Lang;
  paths: string[];
  selectedPath: string;
  onSelectPath: (path: string) => void;
  totalCount: number;
  title?: string;
  /** Правая кнопка или долгое нажатие на папке (убрать папку из медиатеки). */
  onFolderContext?: (info: { x: number; y: number; path: string; name: string }) => void;
}

export const FolderTreePanel: React.FC<FolderTreePanelProps> = ({
  lang,
  paths,
  selectedPath,
  onSelectPath,
  totalCount,
  title,
  onFolderContext,
}) => {
  const unfiledLabel = lang === 'ru' ? 'Без папки' : 'Unfiled';
  const roots = useMemo(() => buildTree(paths, unfiledLabel), [paths, unfiledLabel]);
  const branchPaths = useMemo(() => collectBranchPaths(roots), [roots]);

  // Default to expanded branches so users immediately see how folders diverge;
  // collapsing any branch still displays its recursive totalCount immediately.
  // Пока человек сам ничего не сворачивал: в большой библиотеке раскрыт только верхний уровень, иначе тысячи
  // строк дерева надолго занимают страницу.
  const [userCollapsed, setCollapsedSet] = useState<Set<string> | null>(null);
  const defaultCollapsed = useMemo(() => {
    if (branchPaths.length <= BIG_TREE_BRANCHES) return new Set<string>();
    const top = new Set(roots.map((r) => r.path));
    return new Set(branchPaths.filter((p) => !top.has(p)));
  }, [roots, branchPaths]);
  const collapsedSet = userCollapsed ?? defaultCollapsed;

  // Долгое нажатие на телефоне по строке папки.
  const treeLongPress = (path: string, name: string) => {
    let timer: number | undefined;
    return {
      onTouchStart: (e: React.TouchEvent) => {
        const t = e.touches[0];
        if (!t || !onFolderContext) return;
        const x = t.clientX;
        const y = t.clientY;
        if (timer) window.clearTimeout(timer);
        timer = window.setTimeout(() => onFolderContext({ x, y, path, name }), 500);
      },
      onTouchEnd: () => {
        if (timer) window.clearTimeout(timer);
        timer = undefined;
      },
      onTouchMove: () => {
        if (timer) window.clearTimeout(timer);
        timer = undefined;
      },
      onTouchCancel: () => {
        if (timer) window.clearTimeout(timer);
        timer = undefined;
      },
    };
  };

  const toggleExpanded = (path: string) => {
    setCollapsedSet((prev) => {
      const next = new Set(prev ?? defaultCollapsed);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return next;
    });
  };

  const allCollapsed =
    branchPaths.length > 0 && branchPaths.every((bp) => collapsedSet.has(bp));

  const toggleAllBranches = () => {
    if (allCollapsed) {
      setCollapsedSet(new Set());
    } else {
      setCollapsedSet(new Set(branchPaths));
    }
  };

  const renderNode = (node: FolderTreeNode, depth: number) => {
    const hasChildren = node.children.length > 0;
    const isExpanded = !collapsedSet.has(node.path);
    const isSelected = selectedPath === node.path;

    return (
      <div key={node.path}>
        <div
          className={`flex items-center gap-1 rounded-lg transition-colors ${
            isSelected
              ? 'bg-[var(--bg-active)] text-[var(--accent)] font-semibold'
              : 'text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]'
          }`}
        >
          <button
            type="button"
            onClick={() => (hasChildren ? toggleExpanded(node.path) : onSelectPath(node.path))}
            className="w-5 h-7 flex items-center justify-center shrink-0 text-[var(--text-muted)] cursor-pointer"
            aria-label={
              hasChildren
                ? isExpanded
                  ? lang === 'ru'
                    ? `Свернуть ${node.name}`
                    : `Collapse ${node.name}`
                  : lang === 'ru'
                    ? `Раскрыть ${node.name}`
                    : `Expand ${node.name}`
                : node.name
            }
            tabIndex={hasChildren ? 0 : -1}
          >
            {hasChildren ? (
              <Icon name={isExpanded ? 'chevron-down' : 'chevron-right'} size={13} />
            ) : (
              <span className="w-1.5 h-1.5 rounded-full bg-[var(--border-strong)] opacity-50" />
            )}
          </button>

          <button
            type="button"
            onClick={() => onSelectPath(node.path)}
            {...(onFolderContext ? treeLongPress(node.path, node.name) : {})}
            onContextMenu={(e) => {
              if (!onFolderContext) return;
              e.preventDefault();
              onFolderContext({ x: e.clientX, y: e.clientY, path: node.path, name: node.name });
            }}
            title={`${node.path} (${node.totalCount})`}
            className="flex-1 min-w-0 pr-2.5 py-1.5 text-xs flex items-center justify-between gap-2 text-left cursor-pointer"
          >
            <span className="inline-flex items-center gap-1.5 min-w-0">
              <Icon
                name={hasChildren && isExpanded ? 'folder-tree' : 'folder'}
                size={13}
                className={isSelected ? 'text-[var(--accent)]' : 'text-[var(--text-muted)]'}
              />
              <span className="truncate">{node.name}</span>
            </span>
            <span
              className={`tabular-nums shrink-0 text-[11px] ${
                isSelected ? 'text-[var(--accent)] font-semibold' : 'text-[var(--text-muted)]'
              }`}
              title={
                hasChildren && node.directCount !== node.totalCount
                  ? lang === 'ru'
                    ? `Всего в ветке: ${node.totalCount} (прямо здесь: ${node.directCount})`
                    : `Total in branch: ${node.totalCount} (direct: ${node.directCount})`
                  : undefined
              }
            >
              {node.totalCount}
            </span>
          </button>
        </div>

        {hasChildren && isExpanded && (
          <div
            className="ml-2.5 pl-2.5 border-l border-[var(--border-hairline)] space-y-0.5 mt-0.5"
            data-depth={depth + 1}
          >
            {node.children.map((child) => renderNode(child, depth + 1))}
          </div>
        )}
      </div>
    );
  };

  return (
    <aside className="ms-card p-3 space-y-1.5">
      <div className="px-1.5 pb-1 flex items-center justify-between gap-2 border-b border-[var(--border-hairline)]">
        <span className="text-[11px] font-semibold text-[var(--text-muted)]">
          {title ?? (lang === 'ru' ? 'Дерево папок' : 'Folder tree')}
        </span>
        {branchPaths.length > 0 && (
          <button
            type="button"
            onClick={toggleAllBranches}
            className="text-[11px] text-[var(--text-muted)] hover:text-[var(--accent)] cursor-pointer whitespace-nowrap"
          >
            {allCollapsed
              ? lang === 'ru'
                ? 'Раскрыть'
                : 'Expand'
              : lang === 'ru'
                ? 'Свернуть'
                : 'Collapse'}
          </button>
        )}
      </div>

      <button
        type="button"
        onClick={() => onSelectPath('__all__')}
        className={`w-full px-2.5 py-2 rounded-lg text-xs flex items-center justify-between cursor-pointer ${
          selectedPath === '__all__'
            ? 'bg-[var(--bg-active)] text-[var(--accent)] font-semibold'
            : 'text-[var(--text-secondary)] hover:bg-[var(--bg-hover)]'
        }`}
      >
        <span className="inline-flex items-center gap-2">
          <Icon name="folder-tree" size={14} />
          <span>{lang === 'ru' ? 'Все папки' : 'All folders'}</span>
        </span>
        <span className="tabular-nums opacity-80 text-[11px]">{totalCount}</span>
      </button>

      <div className="space-y-0.5 max-h-[60vh] overflow-y-auto pr-0.5">
        {roots.map((node) => renderNode(node, 0))}
      </div>
    </aside>
  );
};
