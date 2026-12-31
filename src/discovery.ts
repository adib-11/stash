export const choices = {
  random: ["Random inspiration", "Shuffle all eligible saves."],
  weekly: ["Weekly picks", "A consistent order for this week, starting Monday UTC."],
  anniversary: ["On this day", "Saved on this date in a previous year."],
  forgotten: ["Forgotten favorites", "Starred saves added over 30 days ago, with no recorded open in 30 days."],
  unread: ["Unread", "No recorded open from Stash."],
  topics: ["Recent topics", "Other saves in categories you opened in the last 30 days."],
  together: ["Saved together", "Saved on the same local calendar day."],
  project: ["Project", "In the selected collection or topic."],
};
export type Choice = keyof typeof choices;
export const dayMs = 86400000;

export function loadTimes(store: Pick<Storage,"getItem">, key: string): Record<string, number> {
  try {
    return Object.fromEntries(Object.entries(JSON.parse(store.getItem(key) || "{}"))
      .filter(([id,time]) => /^\d+$/.test(id) && typeof time === "number" && Number.isFinite(time))) as Record<string, number>;
  } catch {
    return {};
  }
}

export function recent(times: Record<string,number>, days: number, now: number) {
  return Object.keys(times).filter(id => times[id] > now - days * dayMs).map(Number);
}

export function weeklySeed(now: number) {
  const week = Math.floor((now / dayMs + 3) / 7);
  return (Math.imul(week, 0x9e3779b1) >>> 1) || 1;
}
