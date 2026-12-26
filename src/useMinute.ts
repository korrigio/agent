import { useEffect, useState } from "react";

/** In milliseconds. */
const MINUTE = 60 * 1000;

/** Another number every minute: lessons begin and end, and the day turns, while a page is open. */
export function useMinute() {
  const [minute, setMinute] = useState(0);
  useEffect(() => {
    const timer = setInterval(() => setMinute((count) => count + 1), MINUTE);
    return () => clearInterval(timer);
  }, []);
  return minute;
}
