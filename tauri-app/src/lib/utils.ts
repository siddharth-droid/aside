export { cn } from "cn"

export function sizeToken(name: string) {
  return parseFloat(getComputedStyle(document.documentElement).getPropertyValue(name))
}
