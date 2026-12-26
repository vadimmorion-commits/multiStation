import { FontFamilyId, Lang, ScaleMode, UiScalePercent } from '../types';

export interface FontOption {
  id: FontFamilyId;
  nameRu: string;
  nameEn: string;
  categoryRu: string;
  categoryEn: string;
  license: string;
  cssFamily: string;
  sampleRu: string;
  sampleEn: string;
}

export const SYSTEM_SANS_FALLBACK =
  "ui-sans-serif, system-ui, -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif";
export const SYSTEM_SERIF_FALLBACK =
  "Georgia, Cambria, 'Times New Roman', serif";
export const SYSTEM_MONO_FALLBACK =
  "ui-monospace, Menlo, Consolas, monospace";

export const FONT_OPTIONS: FontOption[] = [
  {
    id: 'system',
    nameRu: 'Системный',
    nameEn: 'System Default',
    categoryRu: 'Стандарт ОС',
    categoryEn: 'OS default',
    license: 'Системный шрифт устройства',
    cssFamily: SYSTEM_SANS_FALLBACK,
    sampleRu: 'Привіт, сім’я! Їжак, єнот і ґудзик · Дом 123',
    sampleEn: 'Family & home · Привіт, ї, є, ґ · 123',
  },
  {
    id: 'inter',
    nameRu: 'Inter',
    nameEn: 'Inter',
    categoryRu: 'Без засечек',
    categoryEn: 'Sans-serif',
    license: 'SIL OFL 1.1',
    cssFamily: `'MS Inter', ${SYSTEM_SANS_FALLBACK}`,
    sampleRu: 'Привіт, сім’я! Їжак, єнот і ґудзик · Дом 123',
    sampleEn: 'Family & home · Привіт, ї, є, ґ · 123',
  },
  {
    id: 'roboto',
    nameRu: 'Roboto',
    nameEn: 'Roboto',
    categoryRu: 'Без засечек',
    categoryEn: 'Sans-serif',
    license: 'SIL OFL 1.1',
    cssFamily: `'MS Roboto', ${SYSTEM_SANS_FALLBACK}`,
    sampleRu: 'Привіт, сім’я! Їжак, єнот і ґудзик · Дом 123',
    sampleEn: 'Family & home · Привіт, ї, є, ґ · 123',
  },
  {
    id: 'pt-sans',
    nameRu: 'PT Sans',
    nameEn: 'PT Sans',
    categoryRu: 'Без засечек',
    categoryEn: 'Sans-serif',
    license: 'SIL OFL 1.1',
    cssFamily: `'MS PT Sans', ${SYSTEM_SANS_FALLBACK}`,
    sampleRu: 'Привіт, сім’я! Їжак, єнот і ґудзик · Дом 123',
    sampleEn: 'Family & home · Привіт, ї, є, ґ · 123',
  },
  {
    id: 'nunito',
    nameRu: 'Nunito',
    nameEn: 'Nunito',
    categoryRu: 'Мягкий без засечек',
    categoryEn: 'Rounded sans',
    license: 'SIL OFL 1.1',
    cssFamily: `'MS Nunito', ${SYSTEM_SANS_FALLBACK}`,
    sampleRu: 'Привіт, сім’я! Їжак, єнот і ґудзик · Дом 123',
    sampleEn: 'Family & home · Привіт, ї, є, ґ · 123',
  },
  {
    id: 'montserrat',
    nameRu: 'Montserrat',
    nameEn: 'Montserrat',
    categoryRu: 'Широкий геометричный',
    categoryEn: 'Wide geometric',
    license: 'SIL OFL 1.1',
    cssFamily: `'MS Montserrat', ${SYSTEM_SANS_FALLBACK}`,
    sampleRu: 'Привіт, сім’я! Їжак, єнот і ґудзик · Дом 123',
    sampleEn: 'Family & home · Привіт, ї, є, ґ · 123',
  },
  {
    id: 'ibm-plex-sans',
    nameRu: 'IBM Plex Sans',
    nameEn: 'IBM Plex Sans',
    categoryRu: 'Деловой без засечек',
    categoryEn: 'Technical sans',
    license: 'SIL OFL 1.1',
    cssFamily: `'MS IBM Plex Sans', ${SYSTEM_SANS_FALLBACK}`,
    sampleRu: 'Привіт, сім’я! Їжак, єнот і ґудзик · Дом 123',
    sampleEn: 'Family & home · Привіт, ї, є, ґ · 123',
  },
  {
    id: 'pt-serif',
    nameRu: 'PT Serif',
    nameEn: 'PT Serif',
    categoryRu: 'С засечками',
    categoryEn: 'Serif',
    license: 'SIL OFL 1.1',
    cssFamily: `'MS PT Serif', ${SYSTEM_SERIF_FALLBACK}`,
    sampleRu: 'Привіт, сім’я! Їжак, єнот і ґудзик · Дом 123',
    sampleEn: 'Family & home · Привіт, ї, є, ґ · 123',
  },
  {
    id: 'lora',
    nameRu: 'Lora',
    nameEn: 'Lora',
    categoryRu: 'Книжный с засечками',
    categoryEn: 'Book serif',
    license: 'SIL OFL 1.1',
    cssFamily: `'MS Lora', ${SYSTEM_SERIF_FALLBACK}`,
    sampleRu: 'Привіт, сім’я! Їжак, єнот і ґудзик · Дом 123',
    sampleEn: 'Family & home · Привіт, ї, є, ґ · 123',
  },
  {
    id: 'merriweather',
    nameRu: 'Merriweather',
    nameEn: 'Merriweather',
    categoryRu: 'Широкий с засечками',
    categoryEn: 'Wide serif',
    license: 'SIL OFL 1.1',
    cssFamily: `'MS Merriweather', ${SYSTEM_SERIF_FALLBACK}`,
    sampleRu: 'Привіт, сім’я! Їжак, єнот і ґудзик · Дом 123',
    sampleEn: 'Family & home · Привіт, ї, є, ґ · 123',
  },
  {
    id: 'comfortaa',
    nameRu: 'Comfortaa',
    nameEn: 'Comfortaa',
    categoryRu: 'Округлый',
    categoryEn: 'Rounded',
    license: 'SIL OFL 1.1',
    cssFamily: `'MS Comfortaa', ${SYSTEM_SANS_FALLBACK}`,
    sampleRu: 'Привіт, сім’я! Їжак, єнот і ґудзик · Дом 123',
    sampleEn: 'Family & home · Привіт, ї, є, ґ · 123',
  },
  {
    id: 'jetbrains-mono',
    nameRu: 'JetBrains Mono',
    nameEn: 'JetBrains Mono',
    categoryRu: 'Моноширинный',
    categoryEn: 'Monospace',
    license: 'SIL OFL 1.1',
    cssFamily: `'MS JetBrains Mono', ${SYSTEM_MONO_FALLBACK}`,
    sampleRu: 'Привіт, сім’я! Їжак, єнот і ґудзик · Дом 123',
    sampleEn: 'Family & home · Привіт, ї, є, ґ · 123',
  },
];

export function normalizeFontFamily(raw: string | undefined): FontFamilyId {
  if (!raw || raw === 'sans') return 'system';
  if (raw === 'serif') return 'pt-serif';
  if (raw === 'mono') return 'jetbrains-mono';
  if (FONT_OPTIONS.some((f) => f.id === raw)) return raw as FontFamilyId;
  return 'system';
}

export function getFontOption(raw: string | undefined): FontOption {
  const id = normalizeFontFamily(raw);
  return FONT_OPTIONS.find((f) => f.id === id) ?? FONT_OPTIONS[0];
}

export interface UiScaleOption {
  id: UiScalePercent;
  factor: number;
  labelRu: string;
  labelEn: string;
  hintRu: string;
  hintEn: string;
}

export const UI_SCALE_OPTIONS: UiScaleOption[] = [
  {
    id: 100,
    factor: 1,
    labelRu: 'Обычный (100 %)',
    labelEn: 'Normal (100%)',
    hintRu: 'Стандартный вид',
    hintEn: 'Standard layout',
  },
  {
    id: 125,
    factor: 1.25,
    labelRu: 'Крупный (125 %)',
    labelEn: 'Large (125%)',
    hintRu: 'Крупнее текст и кнопки',
    hintEn: 'Larger text & buttons',
  },
  {
    id: 150,
    factor: 1.5,
    labelRu: 'Очень крупный (150 %)',
    labelEn: 'Extra Large (150%)',
    hintRu: 'Простой вид на телефоне',
    hintEn: 'Simple view on phone',
  },
  {
    id: 175,
    factor: 1.75,
    labelRu: 'Огромный (175 %)',
    labelEn: 'Huge (175%)',
    hintRu: 'Макс. читаемость и контраст',
    hintEn: 'Max legibility & contrast',
  },
];

export function resolveUiScalePercent(
  uiScale: UiScalePercent | undefined,
  legacyScale: ScaleMode | undefined
): UiScalePercent {
  if (uiScale === 100 || uiScale === 125 || uiScale === 150 || uiScale === 175) {
    return uiScale;
  }
  if (legacyScale === 'large') return 125;
  return 100;
}

export function getScaleFactor(pct: UiScalePercent): number {
  return UI_SCALE_OPTIONS.find((o) => o.id === pct)?.factor ?? 1;
}

export function getScaleLabel(pct: UiScalePercent, lang: Lang): string {
  const opt = UI_SCALE_OPTIONS.find((o) => o.id === pct) ?? UI_SCALE_OPTIONS[0];
  return lang === 'ru' ? opt.labelRu : opt.labelEn;
}

export const FIRST_RUN_SCALE_KEY = 'multistation_scale_chosen_v1';

export function hasChosenScaleOnFirstRun(): boolean {
  try {
    return localStorage.getItem(FIRST_RUN_SCALE_KEY) === '1';
  } catch {
    return false;
  }
}

export function markScaleChosenOnFirstRun(): void {
  try {
    localStorage.setItem(FIRST_RUN_SCALE_KEY, '1');
  } catch {
    // ignore storage errors
  }
}
