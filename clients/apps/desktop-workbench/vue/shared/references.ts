const binary = new Set(("png jpg jpeg gif webp bmp ico avif tiff tif heic heif pdf zip tar gz tgz bz2 xz 7z rar wasm exe " +
  "dll so dylib lib a o obj bin dat db sqlite sqlite3 woff woff2 ttf otf eot mp3 wav ogg mp4 mov webm pyc class jar").split(" "));

export function candidates(files: readonly { path: string; changeKind?: string | null; isBinary?: boolean }[]) {
  return files.filter(file => !file.isBinary && file.changeKind !== "deleted")
    .map(file => file.path.replaceAll("\\", "/").replace(/^\.\//, ""))
    .filter(path => path && !/^(?:\/|[a-z]:)|(?:^|\/)\.\.(?:\/|$)|[\r\n]/i.test(path) &&
      !binary.has(path.split(".").at(-1)!.toLowerCase()));
}

export function compose(text: string, references: readonly string[], paths: readonly string[], truncated: boolean) {
  const refs = new Set(references);
  const body = text.replace(/(^|\s)@([^\s@:]+)(:L\d+(?:-L?\d+)?)?(?=\s|$)/gu,
    (original: string, space: string, raw: string, lines = "") => {
      const path = raw.replaceAll("\\", "/").replace(/^\.\//, "");
      const exact = paths.includes(path);
      const matches = exact ? [path] : (truncated || path.includes("/") ? [] : paths.filter(p => p.endsWith("/" + path)));
      if (matches.length !== 1) return original;
      refs.add(matches[0] + lines);
      return space;
    });
  const header = refs.size ? "[引用工作区文件: " + [...refs].map(path => "@" + path).join(", ") + "]" : "";
  return header ? [header, body.trim()].filter(Boolean).join("\n\n") : body;
}
