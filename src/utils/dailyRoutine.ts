import type { Activity } from "../types";

export const ACTIVITY_LABELS: Record<Activity, string> = {
  coffee: "tomando café",
  lunch: "almoçando",
  dinner: "jantando",
  water: "bebendo água",
  working: "trabalhando",
  chi: "concentrando o ki",
  kick: "treinando chutes",
  fight: "lutando",
  dragon_ball: "com as esferas do dragão",
};

/** Horários locais das refeições, [início, fim). */
const SCHEDULE: { activity: Activity; from: string; to: string }[] = [
  { activity: "coffee", from: "07:00", to: "09:00" },
  { activity: "lunch", from: "12:00", to: "13:30" },
  { activity: "coffee", from: "15:30", to: "16:00" },
  { activity: "dinner", from: "19:00", to: "20:30" },
];

/** Fora das refeições, bebe água nos primeiros minutos de cada hora cheia do dia. */
const WATER = { fromHour: 9, toHour: 22, minutes: 10 };

const toMinutes = (hhmm: string) => {
  const [h, m] = hhmm.split(":").map(Number);
  return h * 60 + m;
};

/** O que o avatar está fazendo neste horário, ou null quando não há rotina. */
export function activityAt(date: Date): Activity | null {
  const minutes = date.getHours() * 60 + date.getMinutes();
  for (const slot of SCHEDULE) {
    if (minutes >= toMinutes(slot.from) && minutes < toMinutes(slot.to)) return slot.activity;
  }
  const hour = date.getHours();
  if (hour >= WATER.fromHour && hour < WATER.toHour && date.getMinutes() < WATER.minutes) return "water";
  return null;
}
