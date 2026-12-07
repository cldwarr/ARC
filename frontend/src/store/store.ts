/**
 * Minimal observable store (ADR-0001: no UI framework).
 *
 * Holds an immutable snapshot; `update` replaces it and notifies listeners
 * only when the value actually changed (Object.is).
 */
export type Listener<T> = (value: T, previous: T) => void;

export interface Store<T> {
  get(): T;
  set(next: T): void;
  update(fn: (current: T) => T): void;
  subscribe(listener: Listener<T>): () => void;
}

export function createStore<T>(initial: T): Store<T> {
  let value = initial;
  const listeners = new Set<Listener<T>>();

  const set = (next: T): void => {
    if (Object.is(next, value)) return;
    const previous = value;
    value = next;
    for (const listener of [...listeners]) {
      try {
        listener(value, previous);
      } catch (error) {
        // One faulty subscriber must not break the others.
        console.error("store listener failed", error);
      }
    }
  };

  return {
    get: () => value,
    set,
    update: (fn) => set(fn(value)),
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
}
