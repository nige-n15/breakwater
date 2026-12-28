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
    LineSeries,
    LineStyle,
    type SeriesMarker,
    type Time,
    TickMarkType,
    type UTCTimestamp,
} from 'lightweight-charts';
import { useEffect, useRef, useState } from 'react';

import { coinTone } from '../colours';
import { when } from '../format';
import { type Candle, currencyName, type MarketData, price, type Quote, ticker } from '../markets';
import { type Theme, useTheme } from '../theme';
import { Coin, type Fill, isAutomatic, type OpenOrder } from './Account';
import Icon from './Icon';
import { Hitch } from './Problem';
import Summary from './Summary';
import { Move, Track } from './Watchlist';

const intervals = [
    { minutes: 15, name: '15 min', each: '15 minutes' },
    { minutes: 60, name: '1 hour', each: 'one hour' },
    { minutes: 240, name: '4 hours', each: 'four hours' },
    { minutes: 1440, name: '1 day', each: 'one day' },
    { minutes: 10080, name: '1 week', each: 'one week' },
];
/** Pixels for each candle to begin with. */
const ROOM = 7;
/** Empty candles after the newest one, so words above it fit. */
const EDGE = 6;

const FONT = "'Spline Sans', sans-serif";

/** To go with app.css. The reds are red enough not to be taken for orange. */
const themes = {
    light: {
        ink: '#162941',
        quiet: '#51637c',
        grid: '#e5eaf3',
        up: '#12a07a',
        down: '#b81f45',
        own: '#162941',
        /** For words on an order's label. */
        label: '#ffffff',
    },
    dark: {
        ink: '#c2badd',
        quiet: '#c2badd',
        grid: '#40375f',
        up: '#68d6b4',
        down: '#ff95a0',
        own: '#ffd34d',
        label: '#110e22',
    },
};

interface Drawn {
    colours: (typeof themes)[Theme];
    chart: IChartApi;
    series: ISeriesApi<'Candlestick' | 'Line'>;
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
    const theme = useTheme();
    const [line, setLine] = useState(false);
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
        const made = draw(box.current, themes[theme], setPointed, line);
        drawn.current = made;
        // Drawn before the typeface arrives, the figures would keep the wrong one.
        void document.fonts
            .load(`13px ${FONT}`)
            .then(() => drawn.current?.chart.applyOptions({ layout: { fontFamily: FONT } }));

        return () => {
            drawn.current = null;
            made.chart.remove();
        };
    }, [theme, line]);

    useEffect(() => {
        if (drawn.current) {
            fill(drawn.current, key, interval, market);
        }
    }, [key, interval, market, theme, line]);

    useEffect(() => {
        if (drawn.current) {
            annotate(drawn.current, orders, marks(trades, market?.candles ?? [], themes[theme].own));
        }
    }, [orders, trades, market, theme, line]);

    const zoom = (times: number) => {
        const scale = drawn.current?.chart.timeScale();
        const range = scale?.getVisibleLogicalRange();
        if (scale && range) {
            scale.setVisibleLogicalRange({
                from: range.to - (range.to - range.from) * times,
                to: range.to,
            });
        }
    };

    return (
        <section className="panel chart" aria-label={`${name} price chart`}>
            <header>
                <h2 className="what" style={coinTone(code)}>
                    <Coin code={code} />
                    <span>
                        {name} <small>in {currencyName(currency)}</small>
                    </span>
                </h2>
                <div className="switch chart-style" role="group" aria-label="Chart style">
                    <button aria-pressed={line} onClick={() => setLine(true)}>
                        Line
                    </button>
                    <button aria-pressed={!line} onClick={() => setLine(false)}>
                        Candles
                    </button>
                </div>
                {quote?.price != null && (
                    <p className="now">
                        <b>{show(quote.price)}</b>
                        {quote.change !== null && <Move change={quote.change} />}
                    </p>
                )}
                {quote?.price != null && quote.low !== null && quote.high !== null && (
                    <p className="range">
                        <span className="sr-only">Lowest today </span>
                        {show(quote.low)}
                        <Track price={quote.price} low={quote.low} high={quote.high} />
                        <span className="sr-only">Highest today </span>
                        {show(quote.high)}
                    </p>
                )}
            </header>
            {problem && <Hitch role="status">{problem}</Hitch>}
            <div className="plot">
                {shown && <Legend candle={shown} interval={interval} show={show} last={shown === candles.at(-1)} />}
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
            <div className="chart-tools">
                <div className="switch" role="group" aria-label="Time per interval">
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
                        <Icon shape="zoomOut" />
                    </button>
                    <button aria-label="Zoom in" onClick={() => zoom(1 / 1.5)}>
                        <Icon shape="zoomIn" />
                    </button>
                    <button onClick={() => drawn.current?.chart.timeScale().scrollToRealTime()}>
                        <Icon shape="latest" />
                        Latest
                    </button>
                </div>
                <details className="guide">
                    <Summary icon="help">How to read this</Summary>
                    <ul>
                        <li>
                            Each {line ? 'point' : 'candle'} covers{' '}
                            {intervals.find((one) => one.minutes === interval)?.each}.
                        </li>
                        {line ? (
                            <li>The line joins the closing prices.</li>
                        ) : (
                            <>
                                <li>Hollow green: the price rose. Solid red: it fell.</li>
                                <li>Thin lines: the highest and lowest prices.</li>
                            </>
                        )}
                        <li>Bars along the bottom: how much was traded.</li>
                        <li>Dashed lines: your waiting orders.</li>
                        <li>Arrows: your trades. “Auto” ones happened by themselves.</li>
                    </ul>
                </details>
            </div>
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
                <dt className="sr-only">{last ? 'Newest candle' : 'Candle'}</dt>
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
export function marks(trades: Fill[], candles: Candle[], color = ''): SeriesMarker<Time>[] {
    const counts = new Map<string, { time: number; buying: boolean; automatic: boolean; count: number }>();
    for (const trade of trades) {
        const time = candles.findLast(([start]) => start <= trade.time)?.[0];
        if (time !== undefined) {
            const buying = trade.side === 'buy';
            const automatic = isAutomatic(trade);
            const key = `${time}:${buying}:${automatic}`;
            counts.set(key, { time, buying, automatic, count: (counts.get(key)?.count ?? 0) + 1 });
        }
    }
    return [...counts.values()]
        .sort((a, b) => a.time - b.time)
        .map(({ time, buying, automatic, count }) => ({
            time: time as UTCTimestamp,
            position: buying ? 'belowBar' : 'aboveBar',
            shape: buying ? 'arrowUp' : 'arrowDown',
            color,
            text: `${automatic ? 'Auto' : 'You'} ${buying ? 'bought' : 'sold'}${count > 1 ? ` ×${count}` : ''}`,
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

function draw(box: HTMLElement, colours: Drawn['colours'], point: (time: number | null) => void, line: boolean): Drawn {
    const still = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    const chart = createChart(box, {
        autoSize: true,
        layout: {
            background: { type: ColorType.Solid, color: 'transparent' },
            textColor: colours.quiet,
            fontFamily: 'sans-serif',
            fontSize: 13,
            // TradingView's licence asks for this link.
            attributionLogo: true,
        },
        grid: { vertLines: { color: colours.grid }, horzLines: { color: colours.grid } },
        rightPriceScale: { borderColor: colours.grid },
        timeScale: { borderColor: colours.grid, timeVisible: true, rightOffset: EDGE },
        crosshair: {
            vertLine: { labelBackgroundColor: colours.ink },
            horzLine: { labelBackgroundColor: colours.ink },
        },
        // The wheel and an up-down swipe must keep scrolling the page.
        handleScroll: {
            mouseWheel: false,
            pressedMouseMove: true,
            horzTouchDrag: true,
            vertTouchDrag: false,
        },
        handleScale: { mouseWheel: false },
        kineticScroll: { touch: !still, mouse: false },
    });
    const series = line
        ? chart.addSeries(LineSeries, {
              color: getComputedStyle(box).getPropertyValue('--main-text'),
              lineWidth: 3,
          })
        : chart.addSeries(CandlestickSeries, {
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
    series.priceScale().applyOptions({ scaleMargins: { top: 0.1, bottom: 0.2 } });

    const drawn: Drawn = {
        colours,
        chart,
        series,
        volume,
        marks: createSeriesMarkers(series, []),
        lines: [],
        orders: [],
        interval: 60,
        key: '',
        newest: 0,
    };
    series.applyOptions({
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
            return {
                ...info,
                priceRange: { minValue: Math.min(low, ...near), maxValue: Math.max(high, ...near) },
            };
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
    const { colours, chart, series, volume } = drawn;
    const rows = market?.candles ?? [];
    const bar = ([time, open, high, low, close]: Candle) => ({
        time: time as UTCTimestamp,
        value: close,
        open,
        high,
        low,
        close,
    });
    const amount = ([time, open, , , close, value]: Candle) => ({
        time: time as UTCTimestamp,
        value,
        color: `${close >= open ? colours.up : colours.down}50`,
    });
    // Adding only what is new leaves the view where the person put it.
    if (drawn.key === key && drawn.newest && rows.length) {
        for (const row of rows.filter(([time]) => time >= drawn.newest)) {
            series.update(bar(row));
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
    series.applyOptions({
        priceFormat: {
            type: 'custom',
            minMove: 1 / 10 ** precision,
            formatter: (value: number) => value.toLocaleString('en-GB', digits),
        },
    });
    series.setData(rows.map(bar));
    volume.setData(rows.map(amount));
    if (rows.length) {
        series.priceScale().applyOptions({ autoScale: true });
        const view = Math.round((chart.chartElement().clientWidth || 600) / ROOM);
        chart.timeScale().setVisibleLogicalRange({
            from: Math.max(0, rows.length - view),
            to: rows.length + EDGE,
        });
    }
}

function annotate(drawn: Drawn, orders: OpenOrder[], own: SeriesMarker<Time>[]) {
    const { colours, series, lines } = drawn;
    lines.forEach((line) => series.removePriceLine(line));
    const priced = orders.filter((order) => order.price !== null);
    drawn.orders = priced.map((order) => order.price ?? 0);
    const color = getComputedStyle(drawn.chart.chartElement()).getPropertyValue('--main-text');
    drawn.lines = priced.map((order) =>
        series.createPriceLine({
            price: order.price ?? 0,
            color,
            lineWidth: 1,
            lineStyle: LineStyle.LargeDashed,
            axisLabelVisible: true,
            axisLabelTextColor: colours.label,
            title: lineTitle(order),
        }),
    );
    drawn.marks.setMarkers(own);
}
