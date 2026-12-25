import { router } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import { explain } from './components/Ask';

/** Kraken's code, such as XBT, and today's figures from midnight UTC. */
export interface Quote {
    code: string;
    name: string;
    available: boolean;
    price: number | null;
    open: number | null;
    high: number | null;
    low: number | null;
    change: number | null;
    decimals: number;
}

/** Time, open, high, low, close, volume. */
export type Candle = [number, number, number, number, number, number];

export interface MarketTrade {
    time: number;
    side: string;
    price: number;
    amount: number;
}

export interface MarketData {
    candles: Candle[];
    trades: MarketTrade[];
    decimals: number;
}

const EVERY = 20_000;
const names: Record<string, string> = { GBP: 'pounds', USD: 'US dollars', EUR: 'euros' };

export const currencyName = (currency: string) => names[currency] ?? currency;

/** The code people know. Kraken has its own for two coins. */
export const ticker = (code: string) => ({ XBT: 'BTC', XDG: 'DOGE' })[code] ?? code;

/** Prices of small coins need every decimal Kraken gives. */
export const price = (value: number, currency: string, decimals: number) =>
    value.toLocaleString('en-GB', {
        style: 'currency',
        currency,
        currencyDisplay: 'narrowSymbol',
        minimumFractionDigits: 2,
        maximumFractionDigits: Math.max(2, decimals),
    });

/** Saves a choice for everyone, and gives the reason when it couldn't be saved. */
export function useSave(url: string) {
    const [problem, setProblem] = useState<string | null>(null);
    const fail = (reason?: string) => {
        setProblem(`That wasn't saved. ${reason ?? 'Please try again in a few minutes.'}`);
        return false;
    };
    const save = (data: Record<string, string | string[] | boolean>) =>
        router.put(url, data, {
            preserveScroll: true,
            onStart: () => setProblem(null),
            onError: (errors) => void fail(Object.values(errors)[0]),
            onHttpException: () => fail(),
            onNetworkError: () => fail("The website can't be reached."),
        });

    return [problem, save] as const;
}

interface Polled<T> {
    key: string;
    data: T | null;
    problem: string | null;
}

/** Fetches again every so often, but only while someone can see the page. A new key starts afresh. */
export function usePolled<T>(url: string | null, key: string, every = EVERY) {
    const [state, setState] = useState<Polled<T>>({ key, data: null, problem: null });

    useEffect(() => {
        if (!url) {
            return;
        }
        const stop = new AbortController();
        let timer: ReturnType<typeof setTimeout> | undefined;
        let busy = false;
        const fail = (problem: string) =>
            setState((before) => ({ key, data: before.key === key ? before.data : null, problem }));
        const load = async () => {
            clearTimeout(timer);
            if (document.hidden || busy) {
                return;
            }
            busy = true;
            try {
                const response = await fetch(url, { headers: { Accept: 'application/json' }, signal: stop.signal });
                const body = await response.text();
                if (response.ok) {
                    setState({ key, data: JSON.parse(body) as T, problem: null });
                } else {
                    fail(explain(response.status, body));
                }
            } catch {
                if (stop.signal.aborted) {
                    return;
                }
                fail("The website can't be reached, so these prices may be old.");
            }
            busy = false;
            timer = setTimeout(() => void load(), every);
        };
        const look = () => void load();
        document.addEventListener('visibilitychange', look);
        look();

        return () => {
            stop.abort();
            clearTimeout(timer);
            document.removeEventListener('visibilitychange', look);
        };
    }, [url, key, every]);

    // The last market's figures must never show under the new one's name.
    return state.key === key ? state : { key, data: null, problem: null };
}
