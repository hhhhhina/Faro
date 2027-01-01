import { useEffect, useId, useRef } from "react";
import { useNavigationStore } from "../stores/navigationStore";

/**
 * Registers a LIFO back-navigation handler while `active` is true.
 * Keeps the latest `onClose` in a ref so re-renders never churn stack order.
 */
export function useBackHandler(
  active: boolean,
  onClose: () => void,
  idPrefix = "overlay",
): void {
  const reactId = useId();
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

  useEffect(() => {
    if (!active) return;
    const id = `${idPrefix}:${reactId}`;
    return useNavigationStore
      .getState()
      .registerOverlay(id, () => onCloseRef.current());
  }, [active, idPrefix, reactId]);
}
