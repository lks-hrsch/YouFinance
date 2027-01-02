import { useEffect, useState } from "react";

/** The tab of a page. Other pages can link to it, e.g. /budget#bills, and the address follows the choice. */
export function useTab<Tab extends string>(
  /** Has to stay the same object */
  tabs: Record<Tab, string>,
  first: Tab
): [Tab, (tab: string) => void] {
  const [tab, setTab] = useState(first);
  useEffect(() => {
    const follow = () => {
      const linked = window.location.hash.slice(1);
      if (Object.hasOwn(tabs, linked)) {
        setTab(linked as Tab);
      }
    };
    follow();
    window.addEventListener("hashchange", follow);
    return () => window.removeEventListener("hashchange", follow);
  }, [tabs]);

  const choose = (chosen: string) => {
    setTab(chosen as Tab);
    window.history.replaceState(null, "", `#${chosen}`);
  };
  return [tab, choose];
}
