import { useLayoutEffect } from "react";

/** Hand App `value` through `register` while this canvas is mounted with both. */
export function useRegistration<T>(register: ((value: T | null) => void) | undefined, value: T) {
  useLayoutEffect(() => {
    if (!register) return;
    register(value);
    return () => register(null);
  }, [register, value]);
}
