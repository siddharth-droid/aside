export { cn } from "cn"

/** A size token from index.css, in px. */
export function sizeToken(name: string) {
  return parseFloat(getComputedStyle(document.documentElement).getPropertyValue(name))
}
