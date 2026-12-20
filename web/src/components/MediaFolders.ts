import { LocalMediaItem } from '../api';

export interface FolderNode {
  key: string;
  label: string;
  items: LocalMediaItem[];
  children: FolderNode[];
  total: number;
}

function splitPath(folder: string): string[] {
  return folder.split(/[\\/]+/).filter(Boolean);
}

/** Плоские группы: одна секция на папку, по алфавиту. */
export function buildFlat(items: LocalMediaItem[]): FolderNode[] {
  const map = new Map<string, LocalMediaItem[]>();
  for (const i of items) {
    const f = i.folder || '';
    const list = map.get(f) ?? [];
    list.push(i);
    map.set(f, list);
  }
  return [...map.entries()]
    .sort((a, b) => a[0].localeCompare(b[0]))
    .map(([f, list]) => ({ key: f, label: f, items: list, children: [], total: list.length }));
}

/** Дерево папок; цепочки из одной вложенной папки сворачиваются в одну строку («C:\Музыка\Rock»). */
export function buildTree(items: LocalMediaItem[]): FolderNode[] {
  const root: FolderNode = { key: '', label: '', items: [], children: [], total: 0 };
  for (const i of items) {
    const parts = splitPath(i.folder || '');
    let node = root;
    let acc = '';
    for (const part of parts) {
      acc = acc ? `${acc}\\${part}` : part;
      let next = node.children.find((c) => c.key === acc);
      if (!next) {
        next = { key: acc, label: part, items: [], children: [], total: 0 };
        node.children.push(next);
      }
      node = next;
    }
    node.items.push(i);
  }
  const finish = (n: FolderNode): FolderNode => {
    n.children = n.children.sort((a, b) => a.label.localeCompare(b.label)).map(finish);
    n.total = n.items.length + n.children.reduce((s, c) => s + c.total, 0);
    if (n.key && n.items.length === 0 && n.children.length === 1) {
      const only = n.children[0];
      return { ...only, label: `${n.label}\\${only.label}` };
    }
    return n;
  };
  const done = finish(root);
  if (done.items.length) {
    return [{ key: '', label: '', items: done.items, children: [], total: done.items.length }, ...done.children];
  }
  return done.children;
}

export function collectIds(n: FolderNode): string[] {
  return [...n.items.map((i) => i.id), ...n.children.flatMap(collectIds)];
}
