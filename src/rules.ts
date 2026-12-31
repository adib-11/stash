// A smart collection rule is stored as an ordinary search filter.
export type Rule = { field: string; value: string };
export const fields = [
  ["site", "Site"], ["type", "Type"], ["tag", "Tag"], ["topic", "Topic"], ["is", "Status"],
  ["after", "Saved on or after"], ["before", "Saved before"], ["meta", "Source detail"],
  ["collection", "Collection"], ["note", "Note"], ["search", "Search text or filter"],
];
export const types = ["Website", "Video", "Post", "Code"];
export const statuses = ["is:unread", "is:reading", "is:read", "is:broken", "is:private",
  "is:tracking", "has:notes", "has:highlights", "has:code", "has:preview", "no:preview"];

export function toText({ field, value }: Rule) {
  value = value.trim();
  if (!value || field === "search" || field === "is") return value;
  if (field === "site") value = value.replace(/^\w+:\/\/|\/.*$/g, "");
  return `${field}:${value.replace(/[:\s]+/g, " ").trim()}`;
}

export function fromText(text: string): Rule {
  if (statuses.includes(text)) return { field: "is", value: text };
  const [field, value, ...more] = text.split(":");
  const known = field !== "is" && field !== "search" && fields.some(([key]) => key === field);
  const listed = field !== "type" || types.includes(value);
  return known && listed && value && !more.length ? { field, value } : { field: "search", value: text };
}
