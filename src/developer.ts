export type Notes = {code:string; language:string; version:string; days:number};
export type Release = {latest?:string; checked?:number; error?:string; retry?:number; dismissed?:string};

export function releaseStatus(notes:Notes, release:Release, now:number) {
  const stale = !!notes.days && (!release.checked || !!release.error ||
    now - release.checked >= notes.days * 86400);
  const alert = !!notes.days && !!release.latest && release.latest !== notes.version &&
    release.latest !== release.dismissed;
  return {stale, alert};
}

// Keep every byte of source as text. Bound the number of DOM nodes for
// dense, minified code and fall back to unstyled text for the remainder.
export function highlight(code:string) {
  const tokens:{kind:string; text:string}[] = [];
  const pattern = /(\/\/[^\n]*|#[^\n]*)|("(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*')|\b(const|let|var|function|fn|def|class|if|else|return|for|in|of|while|import|export|from|new|async|await|pub|mut|use|match|struct|type|interface|true|false|None|null)\b|\b\d+(?:\.\d+)?\b/g;
  let offset = 0;
  for (const m of code.matchAll(pattern)) {
    if (m.index > offset) tokens.push({kind:"", text:code.slice(offset,m.index)});
    tokens.push({kind:m[1] ? "comment" : m[2] ? "string" : m[3] ? "keyword" : "number", text:m[0]});
    offset = m.index + m[0].length;
    if (tokens.length >= 1200) break;
  }
  if (offset < code.length) tokens.push({kind:"",text:code.slice(offset)});
  return tokens;
}
