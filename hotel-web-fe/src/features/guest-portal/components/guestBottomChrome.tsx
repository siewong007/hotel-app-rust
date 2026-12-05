import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from 'react';

interface GuestBottomChromeContextValue {
  cartBarVisible: boolean;
  setCartBarVisible: (id: symbol, visible: boolean) => void;
}

const GuestBottomChromeContext = createContext<GuestBottomChromeContextValue | null>(null);

export function GuestBottomChromeProvider({ children }: { children: ReactNode }) {
  const [activeIds, setActiveIds] = useState<Set<symbol>>(() => new Set());

  const setCartBarVisible = useCallback((id: symbol, visible: boolean) => {
    setActiveIds((prev) => {
      const has = prev.has(id);
      if (has === visible) return prev;
      const next = new Set(prev);
      if (visible) next.add(id);
      else next.delete(id);
      return next;
    });
  }, []);

  const cartBarVisible = activeIds.size > 0;
  const value = useMemo<GuestBottomChromeContextValue>(
    () => ({ cartBarVisible, setCartBarVisible }),
    [cartBarVisible, setCartBarVisible],
  );

  return (
    <GuestBottomChromeContext.Provider value={value}>
      {children}
    </GuestBottomChromeContext.Provider>
  );
}

export function useGuestCartBarVisible(): boolean {
  return useContext(GuestBottomChromeContext)?.cartBarVisible ?? false;
}

export function useRegisterGuestCartBar(visible: boolean): void {
  const ctx = useContext(GuestBottomChromeContext);
  const setCartBarVisible = ctx?.setCartBarVisible;

  useEffect(() => {
    if (!setCartBarVisible) return undefined;
    const id = Symbol('guest-cart-bar');
    setCartBarVisible(id, visible);
    return () => {
      setCartBarVisible(id, false);
    };
  }, [setCartBarVisible, visible]);
}
