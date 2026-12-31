export type Notes = {code:string; language:string; version:string; days:number};
export type Release = {latest?:string; checked?:number; error?:string; retry?:number; dismissed?:string};

export function releaseStatus(notes:Notes, release:Release, now:number) {
  const stale = !!notes.days && (!release.checked || !!release.error ||
    now - release.checked >= notes.days * 86400);
  const alert = !!notes.days && !!release.latest && release.latest !== notes.version &&
    release.latest !== release.dismissed;
  return {stale, alert};
}

const keywords = new Set(
  "const let var function fn def class if else return for in of while import export from new async await pub mut use match struct type interface true false None null".split(" ")
);

function tokenKind(token:string) {
  if (token.startsWith("//") || token.startsWith("#")) return "comment";
  if (token.startsWith('"') || token.startsWith("'")) return "string";
  if (keywords.has(token)) return "keyword";
  if (/^\d/.test(token)) return "number";
  return "";
}

// Preserve the original source and bound DOM nodes for dense snippets.
export function highlight(code:string) {
  const tokens:{kind:string; text:string}[] = [];
  const pattern = /(?:\/\/|#)[^\n]*|["']|\b\d+(?:\.\d+)?\b|\b\w+\b/g;
  let offset = 0;
  let m:RegExpExecArray|null;
  while ((m = pattern.exec(code)) !== null) {
    const kind = tokenKind(m[0]);
    if (!kind) continue;
    if (m.index > offset) tokens.push({kind:"", text:code.slice(offset,m.index)});
    if (kind === "string") pattern.lastIndex = endQuote(code, pattern.lastIndex, m[0]);
    offset = pattern.lastIndex;
    tokens.push({kind, text:code.slice(m.index,offset)});
    if (tokens.length >= 1200) break;
  }
  if (offset < code.length) tokens.push({kind:"",text:code.slice(offset)});
  return tokens;
}

function endQuote(code:string, start:number, quote:string) {
  for (let i = start; i < code.length; i++) {
    if (code[i] === quote) return i+1;
    if (code[i] === "\n") return i;
    if (code[i] === "\\") i++;
  }
  return code.length;
}
