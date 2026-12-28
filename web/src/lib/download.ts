/** Скачать файлы узла по одному: с паузой, иначе браузер и телефон теряют часть запросов. */
export function downloadFiles(files: { url?: string; name: string }[]): void {
  files.filter((f) => f.url).forEach((f, i) => {
    window.setTimeout(() => {
      const link = document.createElement('a');
      link.href = f.url!;
      link.download = f.name;
      document.body.appendChild(link);
      link.click();
      link.remove();
    }, i * 400);
  });
}
