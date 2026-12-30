import React from 'react';

export type IconName =
  | 'home'
  | 'chat'
  | 'phone'
  | 'video'
  | 'mic'
  | 'mic-off'
  | 'cam-off'
  | 'screen-share'
  | 'phone-off'
  | 'media'
  | 'photo'
  | 'film'
  | 'music'
  | 'files'
  | 'folder'
  | 'workspace'
  | 'note'
  | 'check-square'
  | 'calendar'
  | 'book'
  | 'network'
  | 'device'
  | 'shield'
  | 'backup'
  | 'settings'
  | 'help'
  | 'eye'
  | 'eye-off'
  | 'search'
  | 'bell'
  | 'sync'
  | 'plus'
  | 'send'
  | 'paperclip'
  | 'play'
  | 'pause'
  | 'skip-next'
  | 'skip-prev'
  | 'volume'
  | 'sliders'
  | 'subtitles'
  | 'maximize'
  | 'minimize'
  | 'expand-window'
  | 'zoom-in'
  | 'zoom-out'
  | 'rotate'
  | 'download'
  | 'share'
  | 'copy'
  | 'trash'
  | 'lock'
  | 'key'
  | 'check'
  | 'check-double'
  | 'x'
  | 'power'
  | 'chevron-right'
  | 'chevron-left'
  | 'chevron-down'
  | 'menu'
  | 'upload'
  | 'usb'
  | 'wifi'
  | 'globe'
  | 'bluetooth'
  | 'radio'
  | 'plug'
  | 'sparkles'
  | 'sun'
  | 'moon'
  | 'reply'
  | 'pin'
  | 'more'
  | 'pencil'
  | 'info'
  | 'alert'
  | 'headphones'
  | 'speaker'
  | 'shuffle'
  | 'repeat'
  | 'repeat-one'
  | 'list'
  | 'grid'
  | 'folder-tree'
  | 'layers'
  | 'cloud'
  | 'star'
  | 'pip'
  | 'grip'
  | 'arrow-up'
  | 'arrow-down'
  | 'volume-mute'
  | 'queue'
  | 'sort'
  | 'table'
  | 'tv'
  | 'external-link'
  | 'clock'
  | 'eye';

interface IconProps {
  name: IconName;
  size?: number;
  className?: string;
}

/**
 * Unified custom inline SVG icon set for MultiStation (DPP).
 * Zero external CDN or icon font dependencies; consistent 1.75px stroke geometry.
 */
export const Icon: React.FC<IconProps> = ({ name, size = 18, className = '' }) => {
  // Значки растут вместе с размером интерфейса (--icon-scale)
  const scaled = `calc(${size}px * var(--icon-scale, 1))`;
  const common = {
    width: size,
    height: size,
    style: { width: scaled, height: scaled },
    viewBox: '0 0 24 24',
    fill: 'none',
    stroke: 'currentColor',
    strokeWidth: 1.75,
    strokeLinecap: 'round' as const,
    strokeLinejoin: 'round' as const,
    className: `shrink-0 ${className}`,
    'aria-hidden': true,
  };

  switch (name) {
    case 'home':
      return (
        <svg {...common}>
          <path d="M3 10.5L12 3l9 7.5" />
          <path d="M5 9.5V20a1 1 0 0 0 1 1h4.5v-6h3v6H18a1 1 0 0 0 1-1V9.5" />
        </svg>
      );
    case 'chat':
      return (
        <svg {...common}>
          <path d="M21 11.5a8.5 8.5 0 0 1-8.5 8.5c-1.4 0-2.7-.3-3.9-.9L3 20.5l1.4-4.8A8.4 8.4 0 0 1 3.5 11.5 8.5 8.5 0 1 1 21 11.5z" />
          <path d="M8.5 11.5h.01M12 11.5h.01M15.5 11.5h.01" />
        </svg>
      );
    case 'phone':
      return (
        <svg {...common}>
          <path d="M22 16.9v3a2 2 0 0 1-2.2 2A19.8 19.8 0 0 1 3.1 5.2 2 2 0 0 1 5.1 3h3a2 2 0 0 1 2 1.7c.1 1 .4 2 .7 2.9a2 2 0 0 1-.4 2.1L9.1 11a16 16 0 0 0 6 6l1.3-1.3a2 2 0 0 1 2.1-.4c.9.3 1.9.6 2.9.7a2 2 0 0 1 1.6 1.9z" />
        </svg>
      );
    case 'phone-off':
      return (
        <svg {...common}>
          <path d="M10.7 5.1A10 10 0 0 1 21 15.3" />
          <path d="M2 2l20 20" />
          <path d="M16.4 16.4l-1.3 1.3a16 16 0 0 1-8.8-8.8l1.3-1.3" />
          <path d="M20 20a2 2 0 0 1-2.2 1.9A19.8 19.8 0 0 1 3.1 5.2 2 2 0 0 1 5 3h2.5" />
        </svg>
      );
    case 'video':
      return (
        <svg {...common}>
          <rect x="2.5" y="6" width="13.5" height="12" rx="2.5" />
          <path d="M16 10l5.5-3.2v10.4L16 14" />
        </svg>
      );
    case 'cam-off':
      return (
        <svg {...common}>
          <path d="M2 2l20 20" />
          <path d="M10.6 6H14a2 2 0 0 1 2 2v2.4" />
          <path d="M16 10l5.5-3.2v10.4l-2.7-1.6" />
          <path d="M15.8 16A2 2 0 0 1 14 18H4.5a2 2 0 0 1-2-2V8a2 2 0 0 1 1.7-2" />
        </svg>
      );
    case 'mic':
      return (
        <svg {...common}>
          <rect x="9" y="2.5" width="6" height="11" rx="3" />
          <path d="M5.5 10.5a6.5 6.5 0 0 0 13 0" />
          <path d="M12 17v4.5M8.5 21.5h7" />
        </svg>
      );
    case 'mic-off':
      return (
        <svg {...common}>
          <path d="M2 2l20 20" />
          <path d="M9 9v1.5a3 3 0 0 0 5.1 2.1" />
          <path d="M15 9.3V5.5a3 3 0 0 0-5.6-1.5" />
          <path d="M17.5 13.5A6.5 6.5 0 0 1 5.5 10.5" />
          <path d="M12 17v4.5M8.5 21.5h7" />
        </svg>
      );
    case 'screen-share':
      return (
        <svg {...common}>
          <rect x="2.5" y="4" width="19" height="13" rx="2" />
          <path d="M8 21h8M12 17v4" />
          <path d="M12 13V8.5m0 0l-2.5 2.5M12 8.5l2.5 2.5" />
        </svg>
      );
    case 'media':
      return (
        <svg {...common}>
          <rect x="3" y="4" width="18" height="16" rx="3" />
          <path d="M10 9l5.5 3-5.5 3V9z" fill="currentColor" stroke="none" />
        </svg>
      );
    case 'photo':
      return (
        <svg {...common}>
          <rect x="3" y="4" width="18" height="16" rx="2.5" />
          <circle cx="8.5" cy="9" r="1.5" />
          <path d="M21 16l-5.2-5.2a1.5 1.5 0 0 0-2.1 0L7 17.5" />
          <path d="M10 14.5l-1.7-1.7a1.5 1.5 0 0 0-2.1 0L3 16" />
        </svg>
      );
    case 'film':
      return (
        <svg {...common}>
          <rect x="2.5" y="4" width="19" height="16" rx="2" />
          <path d="M7 4v16M17 4v16M2.5 9.5H7M2.5 14.5H7M17 9.5h4.5M17 14.5h4.5" />
        </svg>
      );
    case 'music':
      return (
        <svg {...common}>
          <path d="M9 18V5.5l11-2V16" />
          <circle cx="6.5" cy="18" r="2.5" />
          <circle cx="17.5" cy="16" r="2.5" />
        </svg>
      );
    case 'files':
      return (
        <svg {...common}>
          <path d="M14 3H6.5A2.5 2.5 0 0 0 4 5.5v13A2.5 2.5 0 0 0 6.5 21h11a2.5 2.5 0 0 0 2.5-2.5V9l-6-6z" />
          <path d="M14 3v6h6" />
          <path d="M8 13h8M8 17h5" />
        </svg>
      );
    case 'folder':
      return (
        <svg {...common}>
          <path d="M3 6.5A2.5 2.5 0 0 1 5.5 4h4l2 2.5h7A2.5 2.5 0 0 1 21 9v8.5a2.5 2.5 0 0 1-2.5 2.5h-13A2.5 2.5 0 0 1 3 17.5v-11z" />
        </svg>
      );
    case 'workspace':
      return (
        <svg {...common}>
          <rect x="3" y="3" width="7.5" height="7.5" rx="1.5" />
          <rect x="13.5" y="3" width="7.5" height="7.5" rx="1.5" />
          <rect x="3" y="13.5" width="7.5" height="7.5" rx="1.5" />
          <rect x="13.5" y="13.5" width="7.5" height="7.5" rx="1.5" />
        </svg>
      );
    case 'note':
      return (
        <svg {...common}>
          <path d="M4 5.5A2.5 2.5 0 0 1 6.5 3h11A2.5 2.5 0 0 1 20 5.5v9.5l-5 6H6.5A2.5 2.5 0 0 1 4 18.5v-13z" />
          <path d="M14.5 21v-5.5H20" />
          <path d="M8 8h8M8 12h6" />
        </svg>
      );
    case 'check-square':
      return (
        <svg {...common}>
          <rect x="3.5" y="3.5" width="17" height="17" rx="3" />
          <path d="M8.5 12.2l2.4 2.4 4.8-5.1" />
        </svg>
      );
    case 'calendar':
      return (
        <svg {...common}>
          <rect x="3" y="5" width="18" height="16" rx="2.5" />
          <path d="M8 3v4M16 3v4M3 10h18" />
          <path d="M8 14.5h.01M12 14.5h.01M16 14.5h.01M8 18h.01M12 18h.01" />
        </svg>
      );
    case 'book':
      return (
        <svg {...common}>
          <path d="M4 5.5A2.5 2.5 0 0 1 6.5 3H20v16.5H6.5A2.5 2.5 0 0 0 4 21V5.5z" />
          <path d="M4 18.5A2.5 2.5 0 0 1 6.5 16H20" />
        </svg>
      );
    case 'network':
      return (
        <svg {...common}>
          <circle cx="12" cy="5" r="2.5" />
          <circle cx="5.5" cy="18" r="2.5" />
          <circle cx="18.5" cy="18" r="2.5" />
          <path d="M10.8 7.2L6.8 15.8M13.2 7.2l4 8.6M8 18h8" />
        </svg>
      );
    case 'device':
      return (
        <svg {...common}>
          <rect x="3" y="4" width="18" height="12.5" rx="2" />
          <path d="M7.5 20h9M12 16.5V20" />
        </svg>
      );
    case 'shield':
      return (
        <svg {...common}>
          <path d="M12 2.5l7.5 3v5.7c0 4.9-3.2 9.1-7.5 10.3-4.3-1.2-7.5-5.4-7.5-10.3V5.5L12 2.5z" />
          <path d="M9.2 12.2l2 2 3.8-4.2" />
        </svg>
      );
    case 'backup':
      return (
        <svg {...common}>
          <ellipse cx="12" cy="6" rx="8" ry="3" />
          <path d="M4 6v6c0 1.7 3.6 3 8 3s8-1.3 8-3V6" />
          <path d="M4 12v6c0 1.7 3.6 3 8 3s8-1.3 8-3v-6" />
        </svg>
      );
    case 'settings':
      return (
        <svg {...common}>
          <circle cx="12" cy="12" r="3.2" />
          <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06A1.65 1.65 0 0 0 9 4.6a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9c.26.6.85 1 1.51 1H21a2 2 0 1 1 0 4h-.09c-.66 0-1.25.4-1.51 1z" />
        </svg>
      );
    case 'help':
      return (
        <svg {...common}>
          <circle cx="12" cy="12" r="9" />
          <path d="M9.5 9.2a2.6 2.6 0 0 1 5 .9c0 1.7-2.5 2.1-2.5 3.6" />
          <path d="M12 17.2h.01" />
        </svg>
      );
    case 'eye':
      return (
        <svg {...common}>
          <path d="M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12z" />
          <circle cx="12" cy="12" r="3" />
        </svg>
      );
    case 'eye-off':
      return (
        <svg {...common}>
          <path d="M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12z" />
          <path d="M4 4l16 16" />
        </svg>
      );
    case 'search':
      return (
        <svg {...common}>
          <circle cx="11" cy="11" r="7" />
          <path d="M20.5 20.5l-4.2-4.2" />
        </svg>
      );
    case 'bell':
      return (
        <svg {...common}>
          <path d="M18 8.5A6 6 0 0 0 6 8.5c0 6.5-2.5 8-2.5 8h17S18 15 18 8.5z" />
          <path d="M10.3 20a2 2 0 0 0 3.4 0" />
        </svg>
      );
    case 'sync':
      return (
        <svg {...common}>
          <path d="M20.5 11a8.5 8.5 0 0 0-15.2-4.7M3.5 4v3.5H7" />
          <path d="M3.5 13a8.5 8.5 0 0 0 15.2 4.7M20.5 20v-3.5H17" />
        </svg>
      );
    case 'plus':
      return (
        <svg {...common}>
          <path d="M12 5v14M5 12h14" />
        </svg>
      );
    case 'send':
      return (
        <svg {...common}>
          <path d="M21 3L10 14" />
          <path d="M21 3l-6.5 18-4-7.5L3 9.5 21 3z" />
        </svg>
      );
    case 'paperclip':
      return (
        <svg {...common}>
          <path d="M21 11.2l-8.8 8.8a5.5 5.5 0 0 1-7.8-7.8l9.2-9.2a3.7 3.7 0 0 1 5.2 5.2l-9.2 9.2a1.8 1.8 0 0 1-2.6-2.6l8.4-8.4" />
        </svg>
      );
    case 'play':
      return (
        <svg {...common}>
          <path d="M7 5.5l12 6.5-12 6.5V5.5z" fill="currentColor" stroke="none" />
        </svg>
      );
    case 'pause':
      return (
        <svg {...common}>
          <rect x="6.5" y="5" width="4" height="14" rx="1" fill="currentColor" stroke="none" />
          <rect x="13.5" y="5" width="4" height="14" rx="1" fill="currentColor" stroke="none" />
        </svg>
      );
    case 'skip-next':
      return (
        <svg {...common}>
          <path d="M6 5.5l9 6.5-9 6.5V5.5z" fill="currentColor" stroke="none" />
          <path d="M18 5.5v13" />
        </svg>
      );
    case 'skip-prev':
      return (
        <svg {...common}>
          <path d="M18 5.5l-9 6.5 9 6.5V5.5z" fill="currentColor" stroke="none" />
          <path d="M6 5.5v13" />
        </svg>
      );
    case 'volume':
      return (
        <svg {...common}>
          <path d="M11 5.5L6.5 9H3.5v6h3L11 18.5v-13z" />
          <path d="M15.5 8.5a5 5 0 0 1 0 7M18.5 6a8.5 8.5 0 0 1 0 12" />
        </svg>
      );
    case 'sliders':
      return (
        <svg {...common}>
          <path d="M4 20v-6M4 10V4M12 20v-8M12 8V4M20 20v-4M20 12V4" />
          <circle cx="4" cy="12" r="2" />
          <circle cx="12" cy="10" r="2" />
          <circle cx="20" cy="14" r="2" />
        </svg>
      );
    case 'subtitles':
      return (
        <svg {...common}>
          <rect x="3" y="5" width="18" height="14" rx="2" />
          <path d="M7 13h4M13.5 13h3.5M7 16h7" />
        </svg>
      );
    case 'minimize':
      return (
        <svg {...common}>
          <path d="M9 4v5H4M15 4v5h5M9 20v-5H4M15 20v-5h5" />
        </svg>
      );
    case 'expand-window':
      return (
        <svg {...common}>
          <rect x="3" y="5" width="18" height="14" rx="2" />
          <path d="M13 11l4-4M13 7h4v4" />
        </svg>
      );
    case 'maximize':
      return (
        <svg {...common}>
          <path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5" />
        </svg>
      );
    case 'zoom-in':
      return (
        <svg {...common}>
          <circle cx="11" cy="11" r="7" />
          <path d="M20.5 20.5l-4.2-4.2M11 8v6M8 11h6" />
        </svg>
      );
    case 'zoom-out':
      return (
        <svg {...common}>
          <circle cx="11" cy="11" r="7" />
          <path d="M20.5 20.5l-4.2-4.2M8 11h6" />
        </svg>
      );
    case 'rotate':
      return (
        <svg {...common}>
          <path d="M20 12a8 8 0 1 1-2.3-5.6" />
          <path d="M20 4v4.5h-4.5" />
        </svg>
      );
    case 'download':
      return (
        <svg {...common}>
          <path d="M12 4v11m0 0l-4-4m4 4l4-4" />
          <path d="M4 19.5h16" />
        </svg>
      );
    case 'upload':
      return (
        <svg {...common}>
          <path d="M12 15V4m0 0L8 8m4-4l4 4" />
          <path d="M4 19.5h16" />
        </svg>
      );
    case 'share':
      return (
        <svg {...common}>
          <circle cx="18" cy="5.5" r="2.5" />
          <circle cx="6" cy="12" r="2.5" />
          <circle cx="18" cy="18.5" r="2.5" />
          <path d="M8.3 13.2l7.4 4.1M15.7 6.7l-7.4 4.1" />
        </svg>
      );
    case 'copy':
      return (
        <svg {...common}>
          <rect x="9" y="9" width="11" height="11" rx="2" />
          <path d="M5 15H4.5A1.5 1.5 0 0 1 3 13.5v-9A1.5 1.5 0 0 1 4.5 3h9A1.5 1.5 0 0 1 15 4.5V5" />
        </svg>
      );
    case 'trash':
      return (
        <svg {...common}>
          <path d="M4 7h16M9.5 4h5M7 7l1 13h8l1-13M10 11v5M14 11v5" />
        </svg>
      );
    case 'lock':
      return (
        <svg {...common}>
          <rect x="4.5" y="10.5" width="15" height="10" rx="2" />
          <path d="M8 10.5V7.5a4 4 0 0 1 8 0v3" />
        </svg>
      );
    case 'key':
      return (
        <svg {...common}>
          <circle cx="8" cy="15" r="4" />
          <path d="M11 12l9-9M16 7l3 3M13.5 9.5l2.5 2.5" />
        </svg>
      );
    case 'check':
      return (
        <svg {...common}>
          <path d="M5 12.5l4.5 4.5L19.5 7" />
        </svg>
      );
    case 'check-double':
      return (
        <svg {...common}>
          <path d="M2.5 12.5l4 4L15 7.5M9.5 14l2.5 2.5L21 7.5" />
        </svg>
      );
    case 'x':
      return (
        <svg {...common}>
          <path d="M6 6l12 12M18 6L6 18" />
        </svg>
      );
    case 'power':
      return (
        <svg {...common}>
          <path d="M12 3v8" />
          <path d="M7.2 6.6a7.5 7.5 0 1 0 9.6 0" />
        </svg>
      );
    case 'chevron-right':
      return (
        <svg {...common}>
          <path d="M9 6l6 6-6 6" />
        </svg>
      );
    case 'chevron-left':
      return (
        <svg {...common}>
          <path d="M15 6l-6 6 6 6" />
        </svg>
      );
    case 'chevron-down':
      return (
        <svg {...common}>
          <path d="M6 9l6 6 6-6" />
        </svg>
      );
    case 'menu':
      return (
        <svg {...common}>
          <path d="M4 7h16M4 12h16M4 17h16" />
        </svg>
      );
    case 'usb':
      return (
        <svg {...common}>
          <path d="M12 20V5M12 5l-2.5 2.5M12 5l2.5 2.5" />
          <circle cx="12" cy="20" r="1.5" />
          <path d="M12 15l-4.5-3V9.5M12 13l4.5-2.5V8.5" />
          <circle cx="7.5" cy="9" r="1.2" />
          <rect x="15.3" y="7" width="2.4" height="2.4" rx="0.5" />
        </svg>
      );
    case 'wifi':
      return (
        <svg {...common}>
          <path d="M2.5 9a13.5 13.5 0 0 1 19 0" />
          <path d="M6 12.8a9 9 0 0 1 12 0" />
          <path d="M9.5 16.5a4.5 4.5 0 0 1 5 0" />
          <circle cx="12" cy="19.5" r="1" fill="currentColor" stroke="none" />
        </svg>
      );
    case 'globe':
      return (
        <svg {...common}>
          <circle cx="12" cy="12" r="9" />
          <path d="M3 12h18M12 3a13 13 0 0 1 0 18M12 3a13 13 0 0 0 0 18" />
        </svg>
      );
    case 'bluetooth':
      return (
        <svg {...common}>
          <path d="M7 7.5l10 9-5 4V3.5l5 4-10 9" />
        </svg>
      );
    case 'radio':
      return (
        <svg {...common}>
          <circle cx="12" cy="12" r="2" />
          <path d="M8.5 8.5a5 5 0 0 0 0 7M15.5 8.5a5 5 0 0 1 0 7" />
          <path d="M5.5 5.5a9 9 0 0 0 0 13M18.5 5.5a9 9 0 0 1 0 13" />
        </svg>
      );
    case 'plug':
      return (
        <svg {...common}>
          <path d="M12 22v-5M9 7V3M15 7V3M7 7h10v4a5 5 0 0 1-10 0V7z" />
        </svg>
      );
    case 'sparkles':
      return (
        <svg {...common}>
          <path d="M12 3l2 5.5L19.5 10.5 14 12.5 12 18l-2-5.5L4.5 10.5 10 8.5 12 3z" />
        </svg>
      );
    case 'sun':
      return (
        <svg {...common}>
          <circle cx="12" cy="12" r="4" />
          <path d="M12 2.5v2M12 19.5v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2.5 12h2M19.5 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4" />
        </svg>
      );
    case 'moon':
      return (
        <svg {...common}>
          <path d="M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5z" />
        </svg>
      );
    case 'reply':
      return (
        <svg {...common}>
          <path d="M9 14L4 9l5-5" />
          <path d="M4 9h10.5a5.5 5.5 0 0 1 5.5 5.5V20" />
        </svg>
      );
    case 'pin':
      return (
        <svg {...common}>
          <path d="M12 17v5M8 4h8l-1 5 2.5 3v1.5h-11V12L9 9 8 4z" />
        </svg>
      );
    case 'pencil':
      return (
        <svg {...common}>
          <path d="M4 20h4L19 9a2.1 2.1 0 0 0-4-4L4 16v4z" />
          <path d="M13.5 6.5l4 4" />
        </svg>
      );
    case 'more':
      return (
        <svg {...common}>
          <circle cx="5" cy="12" r="1.4" fill="currentColor" stroke="none" />
          <circle cx="12" cy="12" r="1.4" fill="currentColor" stroke="none" />
          <circle cx="19" cy="12" r="1.4" fill="currentColor" stroke="none" />
        </svg>
      );
    case 'info':
      return (
        <svg {...common}>
          <circle cx="12" cy="12" r="9" />
          <path d="M12 16v-4.5M12 8h.01" />
        </svg>
      );
    case 'alert':
      return (
        <svg {...common}>
          <path d="M10.3 3.9L2.2 18a2 2 0 0 0 1.7 3h16.2a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0z" />
          <path d="M12 9.5v4.5M12 17.5h.01" />
        </svg>
      );
    case 'headphones':
      return (
        <svg {...common}>
          <path d="M4 13v-1a8 8 0 0 1 16 0v1" />
          <rect x="3" y="13" width="4" height="7" rx="1.5" />
          <rect x="17" y="13" width="4" height="7" rx="1.5" />
        </svg>
      );
    case 'speaker':
      return (
        <svg {...common}>
          <rect x="5" y="3" width="14" height="18" rx="2.5" />
          <circle cx="12" cy="14" r="3.2" />
          <circle cx="12" cy="7.5" r="1" fill="currentColor" stroke="none" />
        </svg>
      );
    case 'shuffle':
      return (
        <svg {...common}>
          <path d="M16 3h5v5" />
          <path d="M4 20L21 3" />
          <path d="M21 16v5h-5" />
          <path d="M15 15l6 6" />
          <path d="M4 4l5 5" />
        </svg>
      );
    case 'repeat':
      return (
        <svg {...common}>
          <path d="M17 2l4 4-4 4" />
          <path d="M3 11V9a4 4 0 0 1 4-4h14" />
          <path d="M7 22l-4-4 4-4" />
          <path d="M21 13v2a4 4 0 0 1-4 4H3" />
        </svg>
      );
    case 'repeat-one':
      return (
        <svg {...common}>
          <path d="M17 2l4 4-4 4" />
          <path d="M3 11V9a4 4 0 0 1 4-4h14" />
          <path d="M7 22l-4-4 4-4" />
          <path d="M21 13v2a4 4 0 0 1-4 4H3" />
          <path d="M11.5 10.5l1-.8v4.6" />
        </svg>
      );
    case 'list':
      return (
        <svg {...common}>
          <path d="M8 6h13M8 12h13M8 18h13" />
          <circle cx="4" cy="6" r="1" fill="currentColor" stroke="none" />
          <circle cx="4" cy="12" r="1" fill="currentColor" stroke="none" />
          <circle cx="4" cy="18" r="1" fill="currentColor" stroke="none" />
        </svg>
      );
    case 'grid':
      return (
        <svg {...common}>
          <rect x="3" y="3" width="7" height="7" rx="1.5" />
          <rect x="14" y="3" width="7" height="7" rx="1.5" />
          <rect x="3" y="14" width="7" height="7" rx="1.5" />
          <rect x="14" y="14" width="7" height="7" rx="1.5" />
        </svg>
      );
    case 'folder-tree':
      return (
        <svg {...common}>
          <path d="M4 5v12a2 2 0 0 0 2 2h4" />
          <path d="M4 9h6" />
          <rect x="10" y="6" width="10" height="5" rx="1.5" />
          <rect x="10" y="15" width="10" height="5" rx="1.5" />
        </svg>
      );
    case 'layers':
      return (
        <svg {...common}>
          <path d="M12 3l9 4.5-9 4.5-9-4.5L12 3z" />
          <path d="M3 12l9 4.5 9-4.5" />
          <path d="M3 16.5l9 4.5 9-4.5" />
        </svg>
      );
    case 'cloud':
      return (
        <svg {...common}>
          <path d="M17.5 19H7a4 4 0 0 1-.8-7.9A5.5 5.5 0 0 1 17 9.5a4.5 4.5 0 0 1 .5 9.5z" />
        </svg>
      );
    case 'star':
      return (
        <svg {...common}>
          <path d="M12 3l2.7 5.5 6.1.9-4.4 4.3 1 6.1L12 16.9 6.6 19.8l1-6.1-4.4-4.3 6.1-.9L12 3z" />
        </svg>
      );
    case 'pip':
      return (
        <svg {...common}>
          <rect x="2.5" y="4" width="19" height="16" rx="2.5" />
          <rect x="11.5" y="11" width="7.5" height="6" rx="1" fill="currentColor" stroke="none" opacity="0.85" />
        </svg>
      );
    case 'grip':
      return (
        <svg {...common}>
          <circle cx="9" cy="6" r="1.2" fill="currentColor" stroke="none" />
          <circle cx="15" cy="6" r="1.2" fill="currentColor" stroke="none" />
          <circle cx="9" cy="12" r="1.2" fill="currentColor" stroke="none" />
          <circle cx="15" cy="12" r="1.2" fill="currentColor" stroke="none" />
          <circle cx="9" cy="18" r="1.2" fill="currentColor" stroke="none" />
          <circle cx="15" cy="18" r="1.2" fill="currentColor" stroke="none" />
        </svg>
      );
    case 'arrow-up':
      return (
        <svg {...common}>
          <path d="M12 19V5M6 11l6-6 6 6" />
        </svg>
      );
    case 'arrow-down':
      return (
        <svg {...common}>
          <path d="M12 5v14M6 13l6 6 6-6" />
        </svg>
      );
    case 'volume-mute':
      return (
        <svg {...common}>
          <path d="M11 5.5L6.5 9H3.5v6h3L11 18.5v-13z" />
          <path d="M16 9l5 6M21 9l-5 6" />
        </svg>
      );
    case 'queue':
      return (
        <svg {...common}>
          <path d="M3 6h14M3 12h14M3 18h10" />
          <path d="M18 15l4 2.5-4 2.5V15z" fill="currentColor" stroke="none" />
        </svg>
      );
    case 'sort':
      return (
        <svg {...common}>
          <path d="M4 7h10M4 12h7M4 17h4" />
          <path d="M17 6v12m0 0l-3-3m3 3l3-3" />
        </svg>
      );
    case 'tv':
      return (
        <svg {...common}>
          <rect x="2.5" y="6" width="19" height="13" rx="2.2" />
          <path d="M8.5 2.5L12 6l3.5-3.5" />
          <path d="M9 21.5h6" />
        </svg>
      );
    case 'external-link':
      return (
        <svg {...common}>
          <path d="M14 4h6v6" />
          <path d="M20 4l-9 9" />
          <path d="M18 13v5a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h5" />
        </svg>
      );
    case 'table':
      return (
        <svg {...common}>
          <rect x="3" y="4" width="18" height="16" rx="2" />
          <path d="M3 9.5h18M3 14.5h18M9.5 9.5V20" />
        </svg>
      );
    case 'clock':
      return (
        <svg {...common}>
          <circle cx="12" cy="12" r="9" />
          <path d="M12 7v5l3 2" />
        </svg>
      );
    case 'eye':
      return (
        <svg {...common}>
          <path d="M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12z" />
          <circle cx="12" cy="12" r="3" />
        </svg>
      );
  }
};

export const BrandMark: React.FC<{ size?: number }> = ({ size = 34 }) => (
  // Тот же рисунок и те же цвета, что у значка программы (scripts/make_ico.ps1), в любой теме.
  <svg width={size} height={size} viewBox="0 0 64 64" fill="none" aria-hidden="true" className="shrink-0">
    <rect x="2" y="2" width="60" height="60" rx="12" fill="#0F172A" stroke="#38BDF8" strokeWidth="4" />
    <g transform="translate(5.12 5.12) scale(.84)">
      <path d="M32 13L52 48H12Z" stroke="#38BDF8" strokeWidth="5" strokeLinejoin="round" />
      <circle cx="32" cy="13" r="8.5" fill="#fff" />
      <circle cx="52" cy="48" r="8.5" fill="#fff" />
      <circle cx="12" cy="48" r="8.5" fill="#fff" />
      <circle cx="32" cy="36.5" r="7" fill="#38BDF8" />
    </g>
  </svg>
);
