import {
    CandlestickSeries,
    ColorType,
    createChart,
    createSeriesMarkers,
    HistogramSeries,
    type IChartApi,
    type IPriceLine,
    type ISeriesApi,
    type ISeriesMarkersPluginApi,
    LineStyle,
    type SeriesMarker,
    type Time,
    TickMarkType,
    type UTCTimestamp,
} from 'lightweight-charts';
import { useEffect, useRef, useState } from 'react';

import { when } from '../format';
import { type Candle, currencyName, type MarketData, price, type Quote, ticker } from '../markets';
import { describe, type Fill, type OpenOrder } from './Account';
import { Move } from './Watchlist';

const intervals = [
    { minutes: 15, name: '15 min', each: '15 minutes' },
    { minutes: 60, name: '1 hour', each: 'one hour' },
    { minutes: 240, name: '4 hours', each: 'four hours' },
    { minutes: 1440, name: '1 day', each: 'one day' },
    { minutes: 10080, name: '1 week', each: 'one week' },
];
/** Pixels for each candle to begin with. */
const ROOM = 7;
/** Market trades listed. */
const TAPE = 6;

const colours = {
    ink: '#eaf4f8',
    grid: '#17384b',
    up: '#4fd1a5',
    down: '#ff8a66',
    own: '#ffd34d',
    order: '#c9b0ff',
};

interface Drawn {
    chart: IChartApi;
    candles: ISeriesApi<'Candlestick'>;
    volume: ISeriesApi<'Histogram'>;
    marks: ISeriesMarkersPluginApi<Time>;
    lines: IPriceLine[];
    orders: number[];
    interval: number;
    /** Which market is drawn, and the time of its newest candle. */
    key: string;
    newest: number;
}

export default function Chart({
    code,
    quote,
    currency,
    interval,
    onInterval,
    market,
    problem,
    orders,
    trades,
}: {
    code: string;
    quote: Quote | null;
    currency: string;
    interval: number;
    onInterval: (minutes: number) => void;
    market: MarketData | null;
    problem: string | null;
    orders: OpenOrder[];
    trades: Fill[];
}) {
    const box = useRef<HTMLDivElement>(null);
    const drawn = useRef<Drawn>(null);
    const [pointed, setPointed] = useState<number | null>(null);
    const name = quote?.name ?? ticker(code);
    const missing = quote?.available === false;
    const candles = market?.candles ?? [];
    const decimals = market?.decimals ?? quote?.decimals ?? 2;
    const shown = candles.find(([time]) => time === pointed) ?? candles.at(-1);
    const show = (value: number) => price(value, currency, decimals);
    const key = `${code}:${currency}:${interval}`;

    useEffect(() => {
        if (!box.current) {
            return;
        }
        const made = draw(box.current, setPointed);
        drawn.current = made;

        return () => {
            drawn.current = null;
            made.chart.remove();
        };
    }, []);

    useEffect(() => {
        if (drawn.current) {
            fill(drawn.current, key, interval, market);
        }
    }, [key, interval, market]);

    useEffect(() => {
        if (drawn.current) {
            annotate(drawn.current, orders, marks(trades, market?.candles ?? []));
        }
    }, [orders, trades, market]);

    const zoom = (times: number) => {
        const scale = drawn.current?.chart.timeScale();
        const range = scale?.getVisibleLogicalRange();
        if (scale && range) {
            scale.setVisibleLogicalRange({ from: range.to - (range.to - range.from) * times, to: range.to });
        }
    };

    return (
        <section className="panel" aria-label={`${name} price chart`}>
            <header className="chart-top">
                <h2>
                    {name} <small>in {currencyName(currency)}</small>
                </h2>
                {quote?.price != null && (
                    <p className="now">
                        <b>{show(quote.price)}</b>
                        {quote.change !== null && <Move change={quote.change} />}
                    </p>
                )}
            </header>
            <div className="chart-tools">
                <div className="switch" role="group" aria-label="Time each candle covers">
                    {intervals.map((one) => (
                        <button
                            key={one.minutes}
                            aria-pressed={one.minutes === interval}
                            onClick={() => onInterval(one.minutes)}
                        >
                            {one.name}
                        </button>
                    ))}
                </div>
                <div className="switch zoom" role="group" aria-label="Zoom">
                    <button aria-label="Zoom out" onClick={() => zoom(1.5)}>
                        −
                    </button>
                    <button aria-label="Zoom in" onClick={() => zoom(1 / 1.5)}>
                        +
                    </button>
                    <button onClick={() => drawn.current?.chart.timeScale().scrollToRealTime()}>Latest</button>
                </div>
            </div>
            {shown && <Legend candle={shown} interval={interval} show={show} last={shown === candles.at(-1)} />}
            {problem && (
                <p role="status" className="hitch">
                    {problem}
                </p>
            )}
            <div className="plot">
                <div
                    ref={box}
                    className="canvas"
                    role="img"
                    aria-label={
                        shown && candles.length
                            ? `Price chart of ${name}. The latest price is ${show(candles[candles.length - 1][4])}.`
                            : `Price chart of ${name}`
                    }
                />
                {!candles.length && (
                    <p className="empty">
                        {missing &&
                            `Kraken doesn't sell ${name} for ${currencyName(currency)}. Pick another market or currency.`}
                        {!missing && (problem ? 'The chart will come back when the prices do.' : 'Drawing the chart…')}
                    </p>
                )}
            </div>
            {orders.length > 0 && (
                <div className="here">
                    <h3>Your orders waiting here</h3>
                    <ul>
                        {orders.map((order) => (
                            <li key={order.id}>{describe(order)}</li>
                        ))}
                    </ul>
                </div>
            )}
            <details>
                <summary>How to read this</summary>
                <p>
                    Each candle covers {intervals.find((one) => one.minutes === interval)?.each}. A hollow green one
                    means the price finished higher than it started, and a solid orange one means it finished lower. The
                    thin lines show the highest and lowest prices in that time.
                </p>
                <p>
                    The bars along the bottom show how much was traded. Dashed lines are your waiting orders, and yellow
                    arrows are your own trades. Drag to look further back.
                </p>
            </details>
            {market && market.trades.length > 0 && (
                <div className="here">
                    <h3>Latest trades by everyone</h3>
                    <table className="tape">
                        <thead>
                            <tr>
                                <th>Time</th>
                                <th>Price</th>
                                <th>Amount</th>
                                <th>Type</th>
                            </tr>
                        </thead>
                        <tbody>
                            {market.trades.slice(0, TAPE).map((trade, i) => (
                                <tr key={`${trade.time}-${i}`}>
                                    <td>
                                        {when(trade.time, { hour: '2-digit', minute: '2-digit', second: '2-digit' })}
                                    </td>
                                    <td>{show(trade.price)}</td>
                                    <td>{trade.amount.toLocaleString('en-GB', { maximumSignificantDigits: 4 })}</td>
                                    <td className={trade.side === 'buy' ? 'rose' : 'fell'}>
                                        {trade.side === 'buy' ? 'Buy' : 'Sale'}
                                    </td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </div>
            )}
        </section>
    );
}

export function Legend({
    candle: [time, open, high, low, close],
    interval,
    show,
    last,
}: {
    candle: Candle;
    interval: number;
    show: (value: number) => string;
    last: boolean;
}) {
    return (
        <dl className="legend">
            <div>
                <dt>{last ? 'Newest candle' : 'Candle'}</dt>
                <dd>{moment(time, interval)}</dd>
            </div>
            {Object.entries({ Open: open, High: high, Low: low, Close: close }).map(([name, value]) => (
                <div key={name}>
                    <dt>{name}</dt>
                    <dd>{show(value)}</dd>
                </div>
            ))}
        </dl>
    );
}

/** Kraken's days and weeks are UTC ones. Anything shorter is shown in UK time. */
function moment(time: number, interval: number) {
    return interval >= 1440
        ? when(time, { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' })
        : when(time, { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' });
}

/** Puts each of the person's trades on the candle it happened in. Older ones are left out. */
export function marks(trades: Fill[], candles: Candle[]): SeriesMarker<Time>[] {
    const counts = new Map<string, { time: number; buying: boolean; count: number }>();
    for (const trade of trades) {
        const time = candles.findLast(([start]) => start <= trade.time)?.[0];
        if (time !== undefined) {
            const buying = trade.side === 'buy';
            const found = counts.get(`${time}:${buying}`);
            counts.set(`${time}:${buying}`, { time, buying, count: (found?.count ?? 0) + 1 });
        }
    }
    return [...counts.values()]
        .sort((a, b) => a.time - b.time)
        .map(({ time, buying, count }) => ({
            time: time as UTCTimestamp,
            position: buying ? 'belowBar' : 'aboveBar',
            shape: buying ? 'arrowUp' : 'arrowDown',
            color: colours.own,
            text: `You ${buying ? 'bought' : 'sold'}${count > 1 ? ` ×${count}` : ''}`,
        }));
}

/** A few words that fit beside a line on the chart. */
export function lineTitle({ side, kind }: Pick<OpenOrder, 'side' | 'kind'>) {
    const what = side === 'buy' ? 'Buy' : 'Sell';
    if (kind.startsWith('stop-loss')) {
        return `${what}: stop-loss`;
    }
    return kind.startsWith('take-profit') ? `${what}: take profit` : what;
}

function draw(box: HTMLElement, point: (time: number | null) => void): Drawn {
    const still = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    const chart = createChart(box, {
        autoSize: true,
        layout: {
            background: { type: ColorType.Solid, color: 'transparent' },
            textColor: colours.ink,
            fontFamily: 'Lexend, sans-serif',
            fontSize: 16,
            // TradingView's licence asks for this link.
            attributionLogo: true,
        },
        grid: { vertLines: { color: colours.grid }, horzLines: { color: colours.grid } },
        rightPriceScale: { borderColor: colours.grid },
        timeScale: { borderColor: colours.grid, timeVisible: true, rightOffset: 4 },
        // The wheel and an up-down swipe must keep scrolling the page.
        handleScroll: { mouseWheel: false, pressedMouseMove: true, horzTouchDrag: true, vertTouchDrag: false },
        handleScale: { mouseWheel: false },
        kineticScroll: { touch: !still, mouse: false },
    });
    const candles = chart.addSeries(CandlestickSeries, {
        // A hollow candle has no colour of its own to give the latest price's label.
        priceLineColor: colours.ink,
        upColor: 'transparent',
        borderUpColor: colours.up,
        wickUpColor: colours.up,
        downColor: colours.down,
        borderDownColor: colours.down,
        wickDownColor: colours.down,
    });
    const volume = chart.addSeries(HistogramSeries, {
        priceScaleId: 'volume',
        priceFormat: { type: 'volume' },
        lastValueVisible: false,
        priceLineVisible: false,
    });
    volume.priceScale().applyOptions({ scaleMargins: { top: 0.85, bottom: 0 } });
    candles.priceScale().applyOptions({ scaleMargins: { top: 0.1, bottom: 0.2 } });

    const drawn: Drawn = {
        chart,
        candles,
        volume,
        marks: createSeriesMarkers(candles, []),
        lines: [],
        orders: [],
        interval: 60,
        key: '',
        newest: 0,
    };
    candles.applyOptions({
        // Makes room for orders near the candles. Far ones would squash everything flat.
        autoscaleInfoProvider: (
            original: () => { priceRange: { minValue: number; maxValue: number } | null } | null,
        ) => {
            const info = original();
            if (!info?.priceRange) {
                return info;
            }
            const { minValue: low, maxValue: high } = info.priceRange;
            const near = drawn.orders.filter((order) => order > low - (high - low) && order < high + (high - low));
            return { ...info, priceRange: { minValue: Math.min(low, ...near), maxValue: Math.max(high, ...near) } };
        },
    });
    chart.applyOptions({
        localization: { timeFormatter: (time: Time) => moment(Number(time), drawn.interval) },
        timeScale: {
            tickMarkFormatter: (time: Time, type: TickMarkType) => {
                const zone = drawn.interval >= 1440 ? { timeZone: 'UTC' } : {};
                const seconds = Number(time);
                switch (type) {
                    case TickMarkType.Year:
                        return when(seconds, { year: 'numeric', ...zone });
                    case TickMarkType.Month:
                        return when(seconds, { month: 'short', ...zone });
                    case TickMarkType.DayOfMonth:
                        return when(seconds, { day: 'numeric', month: 'short', ...zone });
                    default:
                        return when(seconds, { hour: '2-digit', minute: '2-digit', ...zone });
                }
            },
        },
    });
    chart.subscribeCrosshairMove(({ time }) => point(time === undefined ? null : Number(time)));

    return drawn;
}

function fill(drawn: Drawn, key: string, interval: number, market: MarketData | null) {
    const { chart, candles, volume } = drawn;
    const rows = market?.candles ?? [];
    const bar = ([time, open, high, low, close]: Candle) => ({ time: time as UTCTimestamp, open, high, low, close });
    const amount = ([time, open, , , close, value]: Candle) => ({
        time: time as UTCTimestamp,
        value,
        color: `${close >= open ? colours.up : colours.down}66`,
    });
    // Adding only what is new leaves the view where the person put it.
    if (drawn.key === key && drawn.newest && rows.length) {
        for (const row of rows.filter(([time]) => time >= drawn.newest)) {
            candles.update(bar(row));
            volume.update(amount(row));
        }
        drawn.newest = Math.max(drawn.newest, rows[rows.length - 1][0]);
        return;
    }
    drawn.interval = interval;
    drawn.key = key;
    drawn.newest = rows.at(-1)?.[0] ?? 0;
    const precision = market?.decimals ?? 2;
    const digits = { minimumFractionDigits: precision, maximumFractionDigits: precision };
    candles.applyOptions({
        priceFormat: {
            type: 'custom',
            minMove: 1 / 10 ** precision,
            formatter: (value: number) => value.toLocaleString('en-GB', digits),
        },
    });
    candles.setData(rows.map(bar));
    volume.setData(rows.map(amount));
    if (rows.length) {
        candles.priceScale().applyOptions({ autoScale: true });
        const view = Math.round(chart.chartElement().clientWidth / ROOM);
        chart.timeScale().setVisibleLogicalRange({ from: Math.max(0, rows.length - view), to: rows.length + 4 });
    }
}

function annotate(drawn: Drawn, orders: OpenOrder[], own: SeriesMarker<Time>[]) {
    const { candles, lines } = drawn;
    lines.forEach((line) => candles.removePriceLine(line));
    const priced = orders.filter((order) => order.price !== null);
    drawn.orders = priced.map((order) => order.price ?? 0);
    drawn.lines = priced.map((order) =>
        candles.createPriceLine({
            price: order.price ?? 0,
            color: colours.order,
            lineWidth: 2,
            lineStyle: LineStyle.Dashed,
            axisLabelVisible: true,
            axisLabelTextColor: '#0b1d2a',
            title: lineTitle(order),
        }),
    );
    drawn.marks.setMarkers(own);
}
