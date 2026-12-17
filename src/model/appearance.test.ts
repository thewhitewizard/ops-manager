import { expect, it } from "vitest";
import { schemeOf } from "./appearance";

it("dresses each theme in the chosen colours", () => {
  expect(schemeOf("classic", "dark", "mocha")).toBe("dark");
  expect(schemeOf("classic", "light", "mocha")).toBe("light");
  expect(schemeOf("catppuccin", "dark", "frappe")).toBe("frappe");
  expect(schemeOf("catppuccin", "light", "macchiato")).toBe("latte");
});
