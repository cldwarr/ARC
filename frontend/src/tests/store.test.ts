import { describe, expect, it, vi } from "vitest";
import { createStore } from "../store/store";

describe("createStore", () => {
  it("notifies subscribers with the new and previous value", () => {
    const store = createStore(1);
    const listener = vi.fn();
    store.subscribe(listener);
    store.set(2);
    expect(listener).toHaveBeenCalledWith(2, 1);
    expect(store.get()).toBe(2);
  });

  it("does not notify when the value is unchanged", () => {
    const store = createStore("a");
    const listener = vi.fn();
    store.subscribe(listener);
    store.set("a");
    store.update((v) => v);
    expect(listener).not.toHaveBeenCalled();
  });

  it("stops notifying after unsubscribe", () => {
    const store = createStore(0);
    const listener = vi.fn();
    const unsubscribe = store.subscribe(listener);
    unsubscribe();
    store.set(1);
    expect(listener).not.toHaveBeenCalled();
  });

  it("keeps notifying other listeners when one throws", () => {
    const store = createStore(0);
    const error = vi.spyOn(console, "error").mockImplementation(() => {});
    const good = vi.fn();
    store.subscribe(() => {
      throw new Error("boom");
    });
    store.subscribe(good);
    store.set(1);
    expect(good).toHaveBeenCalledOnce();
    error.mockRestore();
  });
});
