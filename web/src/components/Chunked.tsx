import React, { useEffect, useRef, useState } from 'react';

// Длинные списки медиатеки: в документе лежат только куски рядом с экраном, остальные заменены пустым местом
// той же высоты. Кусок вне экрана не строится и при обновлении страницы (например, ходе музыки).

/** Делится на 2, 3, 4, 6, 8 и 12: неполных рядов на стыке кусков в сетке нет. Больший кусок заметно дёргает телефон. */
const CHUNK = 24;

interface ChunkProps {
  tag: 'div' | 'tbody';
  className?: string;
  startsVisible: boolean;
  size: number;
  height: React.MutableRefObject<number>;
  render: () => React.ReactNode;
}

function Chunk({ tag, className, startsVisible, size, height, render }: ChunkProps) {
  const ref = useRef<HTMLElement>(null);
  const [visible, setVisible] = useState(startsVisible || typeof IntersectionObserver === 'undefined');
  const own = useRef(0);

  useEffect(() => {
    const el = ref.current;
    if (!el || typeof IntersectionObserver === 'undefined') return;
    const obs = new IntersectionObserver(
      (entries) => {
        const next = entries[entries.length - 1].isIntersecting;
        if (!next && el.offsetHeight) own.current = height.current = el.offsetHeight;
        setVisible(next);
      },
      { rootMargin: '600px 0px' },
    );
    obs.observe(el);
    return () => obs.disconnect();
  }, [height]);

  const space = own.current || Math.round((height.current * size) / CHUNK);
  if (tag === 'tbody') {
    return (
      <tbody ref={ref as React.Ref<HTMLTableSectionElement>} className={className}>
        {visible ? render() : (
          <tr aria-hidden="true">
            <td colSpan={20} style={{ height: space, padding: 0 }} />
          </tr>
        )}
      </tbody>
    );
  }
  return visible ? (
    <div ref={ref as React.Ref<HTMLDivElement>} className={className}>{render()}</div>
  ) : (
    <div ref={ref as React.Ref<HTMLDivElement>} style={{ height: space }} aria-hidden="true" />
  );
}

export function Chunked<T>({
  items,
  tag = 'div',
  className,
  children,
}: {
  items: T[];
  tag?: 'div' | 'tbody';
  className?: string;
  children: (item: T, index: number) => React.ReactNode;
}) {
  const height = useRef(600);
  const chunks: React.ReactNode[] = [];
  for (let from = 0; from < items.length || from === 0; from += CHUNK) {
    chunks.push(
      <Chunk
        key={from}
        tag={tag}
        className={className}
        startsVisible={from < CHUNK}
        size={Math.min(CHUNK, items.length - from)}
        height={height}
        render={() => items.slice(from, from + CHUNK).map((item, i) => children(item, from + i))}
      />,
    );
  }
  return <>{chunks}</>;
}
