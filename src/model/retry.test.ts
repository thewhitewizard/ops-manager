import { expect, it, vi } from "vitest";
import { withRetry } from "./retry";

it("hides a single failure", async () => {
  const action = vi.fn().mockRejectedValueOnce("slow").mockResolvedValue("done");
  expect(await withRetry(action, 0)).toBe("done");
});

it("reports the second failure in a row", async () => {
  const action = vi.fn().mockRejectedValueOnce("first").mockRejectedValue("second");
  await expect(withRetry(action, 0)).rejects.toBe("second");
  expect(action).toHaveBeenCalledTimes(2);
});
