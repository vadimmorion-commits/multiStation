import {
  AmbientMotionMode,
  AmbientStyleMode,
  AmbientThemeId,
  AppSettings,
  ChristmasGarlandMode,
} from '../../types';

/** Описание тем декора и его настройки. Без рисунков: этот файл нужен Настройкам и до загрузки самого декора. */

export const AMBIENT_THEMES: {
  id: AmbientThemeId;
  group: 'everyday' | 'seasonal';
  labelRu: string;
  labelEn: string;
  descRu: string;
  descEn: string;
}[] = [
  {
    id: 'tech',
    group: 'everyday',
    labelRu: 'Техно · Сеть',
    labelEn: 'Tech · Mesh',
    descRu: 'Изометрия ПК, ноутбука, NAS-узла и печатных дорожек (статика + подсветка)',
    descEn: 'Isometric PC, laptop, NAS hub & PCB traces (calm glow)',
  },
  {
    id: 'botanical',
    group: 'everyday',
    labelRu: 'Ботаника',
    labelEn: 'Botanical',
    descRu: 'Колышущиеся ветви, цветы и тёплые светлячки',
    descEn: 'Swaying stems, wildflowers & wandering fireflies',
  },
  {
    id: 'slavic',
    group: 'everyday',
    labelRu: 'Славянский',
    labelEn: 'Slavic',
    descRu: 'Алатырь, Засеянное поле, Древо Жизни и Берегиня (статика)',
    descEn: 'Alatyr, Sown Field, Tree of Life & Bereginya (static)',
  },
  {
    id: 'celtic',
    group: 'everyday',
    labelRu: 'Кельтский',
    labelEn: 'Celtic',
    descRu: 'Плетёнка, трискелион, трикветр и щитовой узел (статика)',
    descEn: 'Woven braids, triskelion, triquetra & shield knot (static)',
  },
  {
    id: 'runes',
    group: 'everyday',
    labelRu: 'Руны',
    labelEn: 'Runes',
    descRu: 'Старший Футарк, Эгисхьяльм, Вегвизир и рунный камень (статика)',
    descEn: 'Elder Futhark, Helm of Awe, Vegvísir & runestone (static)',
  },
  {
    id: 'winter',
    group: 'seasonal',
    labelRu: 'Зима',
    labelEn: 'Winter',
    descRu: 'Морозные папоротники, натуральная ёлочка и снеговик',
    descEn: 'Frost ferns, natural spruce & snowman',
  },
  {
    id: 'march8',
    group: 'seasonal',
    labelRu: '8 Марта',
    labelEn: 'Spring · 8 Mar',
    descRu: 'Колышущиеся тюльпаны, мимоза, тёплое солнце и лепестки',
    descEn: 'Swaying tulips, mimosa, warm sun & blossom petals',
  },
  {
    id: 'autumn',
    group: 'seasonal',
    labelRu: 'Осень',
    labelEn: 'Autumn',
    descRu: 'Падающие кленовые, дубовые и лиственные листья с порывами ветра',
    descEn: 'Falling maple, oak & broadleaf leaves with gentle wind gusts',
  },
  {
    id: 'halloween',
    group: 'seasonal',
    labelRu: 'Хэллоуин',
    labelEn: 'Halloween',
    descRu: 'Паутина, тыква, привидения, летучие мыши и пролёт ведьмы',
    descEn: 'Spiderwebs, jack-o’-lantern, ghosts, bats & flying witch',
  },
  {
    id: 'sea',
    group: 'seasonal',
    labelRu: 'Море',
    labelEn: 'Sea',
    descRu: 'Мягкие лучи солнца, чайки, волны с пеной и солнечная дорожка',
    descEn: 'Soft descending sunbeams, gulls, rolling waves & coastal foam',
  },
  {
    id: 'christmas',
    group: 'seasonal',
    labelRu: 'Новый год',
    labelEn: 'Christmas',
    descRu: 'Еловые ветки, шишки, игрушки и гирлянда с огоньками сверху',
    descEn: 'Spruce boughs, pinecones, baubles & fairy-light garland along the top',
  },
];

export const GARLAND_MODES: {
  id: ChristmasGarlandMode;
  labelRu: string;
  labelEn: string;
  shortRu: string;
  shortEn: string;
}[] = [
  { id: 'twinkle', labelRu: 'Мерцание', labelEn: 'Twinkle', shortRu: 'Мерцание', shortEn: 'Twinkle' },
  { id: 'chase', labelRu: 'Бегущие огни', labelEn: 'Chase wave', shortRu: 'Волна', shortEn: 'Wave' },
  { id: 'alternate', labelRu: 'Чередование', labelEn: 'Alternating', shortRu: 'Парами', shortEn: 'Alt' },
  { id: 'pulse', labelRu: 'Плавное дыхание', labelEn: 'Warm breathe', shortRu: 'Дыхание', shortEn: 'Breathe' },
  { id: 'warm', labelRu: 'Тёплый свет', labelEn: 'Warm white', shortRu: 'Тёплый', shortEn: 'Warm' },
  { id: 'steady', labelRu: 'Ровный цветной', labelEn: 'Steady multi', shortRu: 'Ровный', shortEn: 'Steady' },
];

export const AMBIENT_STYLES: { id: AmbientStyleMode; ru: string; en: string }[] = [
  { id: 'off', ru: 'Выкл', en: 'Off' },
  { id: 'engraving', ru: '1. Гравюра', en: '1. Minimal' },
  { id: 'ornament', ru: '2. Узоры', en: '2. Pattern' },
  { id: 'atmosphere', ru: '3. Атмосфера', en: '3. Atmosphere' },
  { id: 'masterpiece', ru: '4. Шедевр', en: '4. Masterpiece' },
];

export const AMBIENT_MOTIONS: { id: AmbientMotionMode; ru: string; en: string }[] = [
  { id: 'static', ru: 'Статика', en: 'Static' },
  { id: 'gentle', ru: 'Плавно', en: 'Gentle' },
  { id: 'interactive', ru: 'Интерактив', en: 'Interactive' },
];

/** Слабое устройство: мало ядер или памяти, либо телефон с Android (бережём заряд). */
export const isWeakDevice = (() => {
  if (typeof navigator === 'undefined') return false;
  const memory = (navigator as Navigator & { deviceMemory?: number }).deviceMemory;
  return (
    (navigator.hardwareConcurrency || 8) <= 4 || (memory !== undefined && memory <= 4) || /Android/i.test(navigator.userAgent)
  );
})();

export interface AmbientConfig {
  style: AmbientStyleMode;
  theme: AmbientThemeId;
  motion: AmbientMotionMode;
  opacity: number; // 5..100
  speed: number; // 0.2..2.5
  density: number; // 0..2.5
  fps: 30 | 60;
  garland: ChristmasGarlandMode;
}

const clamp = (value: unknown, min: number, max: number, fallback: number) =>
  typeof value === 'number' && Number.isFinite(value) ? Math.max(min, Math.min(max, value)) : fallback;

const pick = <T extends string>(list: { id: T }[], value: unknown, fallback: T): T =>
  list.find((x) => x.id === value)?.id ?? fallback;

/** Настройки декора с проверкой: сохранённые значения могут быть от другой версии. */
export function ambientConfig(s: AppSettings): AmbientConfig {
  return {
    style: pick(AMBIENT_STYLES, s.ambientStyle, 'off'),
    theme: pick(AMBIENT_THEMES, s.ambientTheme, 'christmas'),
    motion: pick(AMBIENT_MOTIONS, s.ambientMotion, isWeakDevice ? 'static' : 'gentle'),
    opacity: clamp(s.ambientOpacity, 5, 100, 55),
    speed: clamp(s.ambientSpeed, 0.2, 2.5, 1),
    density: clamp(s.ambientDensity, 0, 2.5, 1),
    fps: s.ambientFps === 30 ? 30 : 60,
    garland: pick(GARLAND_MODES, s.christmasGarlandMode, 'twinkle'),
  };
}

/** Есть ли в теме летящие предметы, количество которых можно менять. */
export const hasFloatingObjects = (theme: AmbientThemeId, style: AmbientStyleMode): boolean =>
  style === 'masterpiece' ||
  ['winter', 'christmas', 'botanical', 'march8', 'autumn', 'halloween'].includes(theme) ||
  (theme === 'sea' && style === 'atmosphere');

export interface Holiday {
  /** Уникален для каждого года: отказ действует только на этот праздник. */
  key: string;
  theme: AmbientThemeId;
}

/** Праздник, который скоро наступит или идёт сейчас. */
export function currentHoliday(now: Date): Holiday | null {
  const year = now.getFullYear();
  const day = (now.getMonth() + 1) * 100 + now.getDate();
  if (day >= 1220) return { key: `christmas-${year + 1}`, theme: 'christmas' };
  if (day <= 114) return { key: `christmas-${year}`, theme: 'christmas' };
  if (day >= 301 && day <= 308) return { key: `march8-${year}`, theme: 'march8' };
  if (day >= 1024 && day <= 1031) return { key: `halloween-${year}`, theme: 'halloween' };
  return null;
}
