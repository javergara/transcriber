let spanish = true;

export function setLanguage(code: string): void {
  spanish = code.toLowerCase().startsWith("es");
}

/** The text for the language in use, with `{}` filled in order. */
export function tr(es: string, en: string, ...values: (string | number)[]): string {
  let i = 0;
  return (spanish ? es : en).replace(/\{\}/g, () => String(values[i++] ?? ""));
}
