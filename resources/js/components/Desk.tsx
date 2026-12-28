import { useState } from 'react';

import { type MarketData, type Quote, usePolled } from '../markets';
import type { KrakenAccount } from './Account';
import Briefings, { type Briefing } from './Briefing';
import Chart from './Chart';
import Posts from './Posts';
import Tape from './Tape';
import Watchlist from './Watchlist';

export interface Watch {
    currency: string;
    currencies: string[];
    coins: string[];
    commenting: boolean;
    canComment: boolean;
    /** False until X is connected. */
    canShowPosts: boolean;
    /** False until there is a key for pictures. */
    canPaint: boolean;
}

export default function Desk({
    watch,
    briefings,
    account,
    canChange,
    onAsk,
}: {
    watch: Watch;
    briefings: Briefing[];
    account: KrakenAccount | null;
    canChange: boolean;
    onAsk: (question: string) => void;
}) {
    const { currency, coins } = watch;
    const [chosen, setChosen] = useState(coins[0]);
    const [interval, setInterval] = useState(60);
    const code = coins.includes(chosen) ? chosen : coins[0];
    const list = usePolled<{ quotes: Quote[] }>('/watchlist', `${currency}:${coins.join()}`);
    const quote = list.data?.quotes.find((quote) => quote.code === code) ?? null;
    const missing = quote?.available === false;
    const market = usePolled<MarketData>(
        code && !missing ? `/markets/${code}?interval=${interval}` : null,
        `${code}:${currency}:${interval}`,
    );
    const here = (one: { code: string; quote: string }) => one.code === code && one.quote === currency;

    return (
        <div className="desk">
            <Watchlist
                watch={watch}
                quotes={list.data?.quotes ?? null}
                problem={list.problem}
                chosen={code}
                canChange={canChange}
                onChoose={setChosen}
            />
            <div className="middle">
                <Chart
                    code={code}
                    quote={quote}
                    currency={currency}
                    interval={interval}
                    onInterval={setInterval}
                    market={market.data}
                    problem={market.problem}
                    orders={account?.orders.filter(here) ?? []}
                    trades={account?.trades.filter(here) ?? []}
                />
            </div>
            {market.data && market.data.trades.length > 0 && <Tape market={market.data} currency={currency} />}
            <Briefings
                watch={watch}
                briefings={briefings}
                quotes={list.data?.quotes ?? null}
                canChange={canChange}
                onAsk={onAsk}
            />
            <Posts coins={coins} connected={watch.canShowPosts} />
        </div>
    );
}
