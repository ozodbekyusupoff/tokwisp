const BLOCK = /<pre[^>]*data-language="mermaid"[^>]*>[\s\S]*?<\/pre>/g;

/** GitHub draws the Mermaid block of a guide. The site shows a drawing of the same content instead, so it needs no script. */
export function drawn(html: string, svg: string | undefined): string {
  return html.replace(BLOCK, () => {
    if (!svg) throw new Error('A guide has a Mermaid block but no drawing in src/assets/diagrams');
    return `<figure>${svg}</figure>`;
  });
}
