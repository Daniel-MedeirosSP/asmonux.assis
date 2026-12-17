import { describe, expect, it } from "vitest";
import { activityAt } from "./dailyRoutine";

const at = (hhmm: string) => {
  const [h, m] = hhmm.split(":").map(Number);
  return activityAt(new Date(2026, 11, 8, h, m));
};

describe("rotina do dia pelo horário", () => {
  it("toma café de manhã e à tarde", () => {
    expect(at("07:00")).toBe("coffee");
    expect(at("08:59")).toBe("coffee");
    expect(at("15:45")).toBe("coffee");
  });

  it("almoça e janta nos horários das refeições", () => {
    expect(at("12:00")).toBe("lunch");
    expect(at("13:29")).toBe("lunch");
    expect(at("19:30")).toBe("dinner");
    expect(at("20:29")).toBe("dinner");
  });

  it("bebe água no começo de cada hora, fora das refeições", () => {
    expect(at("10:05")).toBe("water");
    expect(at("16:00")).toBe("water");
    expect(at("21:09")).toBe("water");
    // Refeição tem prioridade sobre a água.
    expect(at("12:05")).toBe("lunch");
  });

  it("sem rotina no resto do tempo e de madrugada", () => {
    expect(at("10:30")).toBeNull();
    expect(at("13:30")).toBeNull();
    expect(at("22:05")).toBeNull();
    expect(at("03:00")).toBeNull();
  });
});
