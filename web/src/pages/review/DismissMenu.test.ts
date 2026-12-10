import { describe, expect, it } from "vitest";
import { placePopup } from "./DismissMenu";

const pop = { width: 210, height: 180 };

describe("placePopup (the dismiss menu stays inside the window)", () => {
  it("opens under the button when it fits", () => {
    expect(placePopup({ left: 100, top: 100, bottom: 124 }, pop, 1440, 900)).toEqual({ left: 100, top: 126 });
  });

  it("slides left at the right edge", () => {
    expect(placePopup({ left: 1380, top: 100, bottom: 124 }, pop, 1440, 900)).toEqual({ left: 1440 - 210 - 8, top: 126 });
  });

  it("flips above the button at the bottom edge", () => {
    expect(placePopup({ left: 100, top: 800, bottom: 824 }, pop, 1440, 900)).toEqual({ left: 100, top: 800 - 180 - 2 });
  });

  it("never leaves the top or left of the window", () => {
    const r = placePopup({ left: -50, top: 40, bottom: 64 }, { width: 210, height: 900 }, 1440, 900);
    expect(r.left).toBe(8);
    expect(r.top).toBe(8);
  });
});
