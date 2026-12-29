// Подгрузка уровня «Шедевр»: движок и рисунки только выбранной темы. Пока они грузятся, ничего не рисуется.
import React, { Suspense, lazy, useEffect, useState } from 'react';
import { AmbientThemeId } from '../../../types';
import type { MasterpieceScene, MasterpieceStageProps } from './MasterpieceStage';

const MasterpieceStage = lazy(() => import('./MasterpieceStage'));

const SCENES: Record<AmbientThemeId, () => Promise<MasterpieceScene>> = {
  tech: () => import('./scenes/tech'),
  botanical: () => import('./scenes/botanical'),
  slavic: () => import('./scenes/slavic'),
  celtic: () => import('./scenes/celtic'),
  runes: () => import('./scenes/runes'),
  winter: () => import('./scenes/winter'),
  march8: () => import('./scenes/march8'),
  autumn: () => import('./scenes/autumn'),
  halloween: () => import('./scenes/halloween'),
  sea: () => import('./scenes/sea'),
  christmas: () => import('./scenes/christmas'),
};

const MasterpieceLayer: React.FC<Omit<MasterpieceStageProps, 'scene'>> = (props) => {
  const { theme } = props;
  const [loaded, setLoaded] = useState<{ theme: AmbientThemeId; scene: MasterpieceScene } | null>(null);
  useEffect(() => {
    let live = true;
    // Не загрузилось (например, узел выключили): декор просто не появляется.
    SCENES[theme]().then(
      (scene) => live && setLoaded({ theme, scene }),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [theme]);
  if (loaded?.theme !== theme) return null;
  return (
    <Suspense fallback={null}>
      <MasterpieceStage key={theme} {...props} scene={loaded.scene} />
    </Suspense>
  );
};

export default MasterpieceLayer;
