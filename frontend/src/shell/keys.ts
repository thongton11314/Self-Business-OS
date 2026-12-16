// The Ask shortcut's label (#528): ⌘K on Apple devices, Ctrl K everywhere else.
export function isApple(nav: { platform?: string; userAgent?: string; userAgentData?: { platform?: string } } = navigator as never): boolean {
  const p = nav.userAgentData?.platform || nav.platform || nav.userAgent || "";
  return /mac|iphone|ipad|ipod/i.test(p);
}

export function askShortcut(apple: boolean = isApple()): string {
  return apple ? "⌘K" : "Ctrl K";
}
