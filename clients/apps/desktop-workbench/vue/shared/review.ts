export function relativeFile(path: string) {
  return !!path && path === path.trim() && !/[\\:\p{Cc}]/u.test(path) &&
    path.split("/").every(part => !!part && part !== "." && part !== "..");
}
