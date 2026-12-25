import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vite-plus/test';

import { money, terms, type OpenOrder } from '../../resources/js/components/Account';
import ChangeSettings, { changes, current, payload } from '../../resources/js/components/ChangeSettings';
import Home, { type Props } from '../../resources/js/pages/Home';

vi.mock('@inertiajs/react', () => ({
    Link: 'a',
    router: {},
    usePoll: vi.fn(),
    useHttp: () => ({ processing: false }),
}));

const day = 1781049600;
const market = Array.from({ length: 120 }, (_, i) => ({ day: day + i * 86400, close: 50000 + i * 10, average: 50000 }));
const pot = (size: number, more = {}) => ({
    size,
    start: 200,
    value: 200,
    cash: 200,
    bitcoin: 0,
    locked: false,
    maxDrop: 35,
    lockAt: 130,
    since: day,
    ...more,
});
const live = {
    start: 200,
    value: 203.5,
    cash: 150,
    bitcoin: 53.5,
    floor: 156,
    since: day,
    updated: day,
    stale: false,
    buying: true,
    stopped: false,
    halted: false,
    problem: null,
    trades: [{ id: 1, size: 25, time: day, side: 'Buy', amount: 49.2, fee: 0.39 }],
};
const rules = {
    averageDays: 50,
    checkMinutes: 5,
    maxLoss: 22,
    feePercent: 0.8,
    practiceSlipPercent: 0.05,
    real: { size: 25, limit: 200, buySlipPercent: 0.5, sellSlipPercent: 2, buysPerDay: 3 },
};
const props: Props = {
    colours: null,
    rules,
    watch: {
        currency: 'USD',
        currencies: ['GBP', 'USD', 'EUR'],
        coins: ['XBT'],
        commenting: true,
        canComment: true,
        canShowPosts: true,
    },
    briefings: [],
    account: null,
    desk: null,
    live: null,
    automatic: { on: false, lostOut: false, halted: null, problem: null, unchecked: [] },
    name: 'Wayne Smith',
    canChange: false,
    buying: true,
    stopped: false,
    floor: 312,
    updated: day,
    stale: false,
    signal: { ...market[119], rising: true },
    market,
    pots: [
        pot(25, { value: 210, cash: 150, bitcoin: 60 }),
        pot(55, { value: 188.5, cash: 90, bitcoin: 98.5, lockAt: 100 }),
    ],
    trades: [{ id: 1, size: 25, time: day, side: 'Buy', amount: 49.6, fee: 0.4 }],
};
const order: OpenOrder = {
    id: 'O1',
    code: 'XBT',
    name: 'Bitcoin',
    quote: 'GBP',
    side: 'sell',
    kind: 'limit',
    amount: 0.002,
    filled: 0,
    price: 45000,
    limit: null,
    now: 40000,
    borrowed: false,
    placed: day,
    text: 'sell it',
};
const account: NonNullable<Props['account']> = {
    checked: day,
    stale: false,
    problem: null,
    total: 270.5,
    assets: [
        { code: 'XBT', name: 'Bitcoin', amount: 0.005, inOrders: 0.002, locked: 0, value: 190, paid: 180.4 },
        { code: 'GBP', name: 'Pounds', amount: 80.5, inOrders: 0, locked: 0, value: 80.5, paid: null },
        { code: 'ODD', name: 'ODD', amount: 3, inOrders: 0, locked: 3, value: null, paid: null },
    ],
    orders: [order],
    trades: [
        {
            id: 'T1',
            time: day,
            code: 'XBT',
            name: 'Bitcoin',
            quote: 'GBP',
            side: 'buy',
            amount: 0.005,
            price: 35800,
            cost: 179,
            fee: 1.4,
            origin: 'stop-loss',
        },
    ],
};
const text = (more: Partial<Props> = {}) =>
    renderToStaticMarkup(<Home {...props} {...more} />)
        .replaceAll('&#x27;', "'")
        .replace(/<[^>]*>/g, '');
const nothing = { pots: [], market: [], signal: null, trades: [], updated: null };

describe('home', () => {
    it('says in plain words what the money is doing and how far it can fall', () => {
        const page = text();
        for (const words of [
            'Wayne.',
            'Practice money',
            "You're holding some Bitcoin.",
            'above its 50-day average',
            '£210.00',
            'Up £10.00',
            'Down £11.50',
            '£100.00',
            'Bought £49.60 of Bitcoin',
        ]) {
            expect(page).toContain(words);
        }
        expect(page).not.toMatch(/Smith|NaN|undefined/);
    });

    it('keeps trades someone asked for apart from the pots', () => {
        const trades = [{ id: 1, size: 100, time: day, side: 'Buy', amount: 39.68, fee: 0.32 }];
        const page = text({ desk: { start: 200, value: 199.6, cash: 160, bitcoin: 39.6, since: day, trades } });
        expect(page).toContain('Your practice account');
        expect(page).toContain('Bought £39.68 of Bitcoin. The fee was £0.32.');
        expect(page).toContain('Practice pots');
        expect(text()).not.toContain('Your practice account');
        expect(text()).toContain('Ask a question');
    });

    it('puts the Kraken account first and tucks the unused rule away', () => {
        const page = text({ ...nothing, account, buying: false, canChange: true });
        for (const words of [
            'Real money',
            'You have £270.50 on Kraken.',
            'Bitcoin£190.00',
            '0.005 BTCCost £180.40',
            'Up £9.60 (5.3%)',
            '0.002 BTC in orders 0.003 BTC free',
            'No price',
            'Not in your total',
            '3 ODD staked or on hold',
            'Sell Bitcoin at£45,000.00 or more12.5% away',
            'Bought Bitcoin£179.00',
            '0.005 BTC at £35,800.00',
            '£1.40 fee',
            'Automatic: stop-loss',
            'The 50-day rule (not running)',
            'Start the practice run',
        ]) {
            expect(page).toContain(words);
        }
        expect(page).not.toMatch(
            /No real money is being used|Nothing is running yet|NaN|undefined|couldn't be updated/,
        );
        // Once it runs, the rule is no longer hidden.
        expect(text({ account })).not.toContain('not running');
        expect(text({ account, live })).toContain('part of your Kraken account, not on top of it');
    });

    it('starts on the market, with a switch to the account once there is one', () => {
        const page = renderToStaticMarkup(<Home {...props} account={account} />);
        const [market, own] = [...page.matchAll(/<div class="view"([^>]*)>/g)].map(([, attributes]) => attributes);
        expect(market).not.toContain('hidden');
        expect(own).toContain('hidden');
        expect(page).toContain('What to show');

        for (const none of [null, { ...account, checked: null }]) {
            expect(renderToStaticMarkup(<Home {...props} account={none} />)).not.toContain('What to show');
        }
    });

    it('never leaves a button or link with only an icon to explain it', () => {
        const page = renderToStaticMarkup(<Home {...props} account={account} live={live} canChange />);
        const pressable = [...page.matchAll(/<(button|a)\b([^>]*)>(.*?)<\/\1>/g)];
        expect(pressable.length).toBeGreaterThan(10);
        for (const [all, , attributes, inside] of pressable) {
            expect(attributes.includes('aria-label=') || inside.replace(/<[^>]*>/g, '').trim(), all).toBeTruthy();
        }
    });

    it('says which edition it is without claiming to be Kraken', () => {
        const page = text({ account });
        expect(page).toContain('Kraken Edition');
        expect(page).toContain("Kraken doesn't make, run or endorse it");
        expect(page).toContain('TradingView Lightweight Charts');
        expect(page.indexOf('Market assistant')).toBeLessThan(page.indexOf('What you own'));
    });

    it('folds small leftovers into one line but keeps anything tied up in an order', () => {
        const dust = { name: 'Dust', amount: 3, inOrders: 0, locked: 0, value: 0.2, paid: null };
        const assets = [
            ...account.assets,
            { ...dust, code: 'AAA' },
            { ...dust, code: 'BBB', value: 0.11 },
            { ...dust, code: 'CCC', name: 'Busy', inOrders: 3 },
        ];
        const page = text({ account: { ...account, assets } });
        expect(page).toContain('2 small leftovers, worth £0.31');
        expect(page.indexOf('Busy')).toBeLessThan(page.indexOf('small leftovers'));
        // With nothing else there, they are the account.
        expect(text({ account: { ...account, assets: [{ ...dust, code: 'AAA' }] } })).not.toContain('small leftover');
    });

    it('says a cost is approximate when it was paid in another currency', () => {
        expect(text({ account })).not.toContain('Cost about');
        const trades = [{ ...account.trades[0], quote: 'USD' }];
        expect(text({ account: { ...account, trades } })).toContain('Cost about £180.40');
    });

    it('shows a loss, a level result and coins that are all tied up', () => {
        const [bitcoin] = account.assets;
        const holding = (more: object) =>
            text({ ...nothing, account: { ...account, assets: [{ ...bitcoin, ...more }] } });
        expect(holding({ paid: 200 })).toContain('Down £10.00 (5.0%)');
        expect(holding({ paid: 190 })).toContain('Level');
        expect(holding({ inOrders: 0.005 })).toContain('All in orders');
        expect(holding({ paid: null })).not.toMatch(/Up £|Down £|Cost|NaN/);
        expect(holding({ inOrders: 0 })).not.toMatch(/in orders|free/);
    });

    it('says when the Kraken account is loading, empty or out of date', () => {
        const waiting = { ...account, checked: null, assets: [], orders: [], trades: [] };
        expect(text({ ...nothing, account: waiting })).toContain('Reading your Kraken account.');
        expect(text({ ...nothing, account: waiting })).not.toContain('This account is empty');
        const empty = text({ ...nothing, account: { ...waiting, checked: day } });
        expect(empty).toContain('This account is empty.');
        expect(empty).toContain('Waiting ordersNone.');
        expect(empty).toContain('Latest tradesNone yet.');
        const old = text({ account: { ...account, stale: true, problem: 'Kraken is closed' } });
        expect(old).toContain("Your Kraken account couldn't be updated. These figures are from 10 June");
        expect(old).toContain('The reason: Kraken is closed.');
        expect(old).toContain('£270.50');
    });

    it('describes every kind of waiting order', () => {
        const say = (more: Partial<OpenOrder>) => {
            const { title, price, or, more: rest } = terms({ ...order, ...more });
            return [title, price, or, rest].filter(Boolean).join(' ');
        };
        expect(say({})).toBe('Sell Bitcoin at £45,000.00 or more');
        expect(say({ side: 'buy' })).toBe('Buy Bitcoin at £45,000.00 or less');
        expect(say({ kind: 'market' })).toBe('Sell Bitcoin at the next price');
        expect(say({ kind: 'stop-loss' })).toBe('Sell Bitcoin if it falls to £45,000.00');
        expect(say({ kind: 'stop-loss', side: 'buy' })).toContain('if it rises to');
        expect(say({ kind: 'take-profit' })).toContain('if it rises to');
        expect(say({ kind: 'take-profit', side: 'buy' })).toContain('if it falls to');
        expect(say({ kind: 'stop-loss-limit', limit: 44000 })).toBe(
            'Sell Bitcoin if it falls to £45,000.00 for £44,000.00 or more',
        );
        expect(say({ kind: 'trailing-stop', price: null })).toBe('Sell Bitcoin Kraken calls it "sell it"');

        const card = (more: Partial<OpenOrder>) => text({ account: { ...account, orders: [{ ...order, ...more }] } });
        expect(card({ filled: 0.0005 })).toContain('0.0005 of 0.002 BTC done');
        expect(card({ borrowed: true })).toContain('can lose more than you put in');
        expect(card({ now: null })).not.toMatch(/away|NaN/);
        expect(card({ kind: 'market', price: null })).toContain('Sell Bitcoin at the next price0.002 BTC');
        expect(money(0.00000812, 'GBP')).toBe('£0.00000812');
        expect(money(0.5, 'XBT')).toBe('0.5 XBT');
    });

    it('explains waiting in cash', () => {
        const signal = { day, close: 40000, average: 50000, rising: false };
        const page = text({ signal, pots: [pot(25), pot(55)], trades: [] });
        expect(page).toContain('20% below its 50-day average');
        expect(page).toContain('will buy after a day');
        expect(text({ signal, buying: false })).not.toContain('will buy after a day');
        expect(page).toContain('No trades yet');
        expect(page).toContain('Level with where it started');
    });

    it('puts problems first', () => {
        expect(text({ stale: true })).toContain('out of date');
        expect(text({ buying: false })).toContain('Buying is paused');
        expect(text({ pots: [pot(25, { locked: true })] })).toContain('reached its drop limit');
        expect(text({ ...nothing, buying: false })).toContain('Nothing is running yet');
        expect(text(nothing)).toContain('about to start');
    });

    it('explains the fund floor and never offers to resume past it', () => {
        expect(text()).toContain('sell everything if together they fall to £312.00');
        const page = text({ stopped: true, buying: true, canChange: true });
        expect(page).toContain('The practice pots hit their floor');
        expect(page).not.toMatch(/Resume buying|Pause buying|will buy after/);
    });

    it('keeps real money apart from practice money', () => {
        expect(text()).toContain('No real money is being used');
        const page = text({ live });
        for (const words of ['Real money', '£203.50', 'Up £3.50', 'It sells everything if it falls to', '£156.00']) {
            expect(page).toContain(words);
        }
        expect(page).toContain('Bought £49.20 of Bitcoin. The fee was £0.39.');
        expect(page.indexOf('£203.50')).toBeLessThan(page.indexOf('£210.00'));
        expect(page).toContain('Practice pots');
        expect(page).not.toContain('No real money is being used');
        expect(text({ live, ...nothing })).toContain('£203.50');
        expect(text({ live, ...nothing })).not.toContain('pots will appear');
        expect(page).toContain('While it stays above, the fund holds some.');
        // The practice switch must not change what is said about real money.
        const below = { day, close: 40000, average: 50000, rising: false };
        expect(text({ live, signal: below, buying: false })).toContain('The fund will buy after a day');
        expect(text({ live: { ...live, buying: false }, signal: below })).not.toContain('will buy after a day');
    });

    it('says plainly when real trading has a problem', () => {
        const problem = 'Kraken holds less Bitcoin than this fund should have.';
        expect(text({ live: { ...live, halted: true, problem } })).toContain('Real trading has halted');
        const stuck = text({ live: { ...live, halted: true, stopped: true, bitcoin: 0.001, problem } });
        expect(stuck).toContain('No Bitcoin is being sold while it is halted');
        expect(stuck).not.toContain('The last Bitcoin is being sold');
        expect(text({ live: { ...live, problem } })).toContain(problem);
        expect(text({ live: { ...live, stale: true } })).toContain('real money figures are out of date');
        expect(text({ live: { ...live, buying: false } })).toContain('Real buying is paused');
        expect(text({ live: { ...live, buying: false, stopped: true } })).toContain('Real trading is stopped');
        expect(text({ live: { ...live, buying: false, stopped: true } })).not.toContain('Real buying is paused');
    });

    it('lets only full-access people stop real trading, and never offers to start it', () => {
        expect(text({ live })).not.toContain('Stop and sell');
        expect(text({ live, canChange: true })).toContain('Stop and sell');
        const stopped = text({ live: { ...live, stopped: true, buying: false }, canChange: true });
        expect(stopped).not.toMatch(/Stop and sell|Start real/);
    });

    it('shows every trigger and limit, with practice ones only when there are pots', () => {
        const practice = text();
        for (const words of ['How it decides', 'above its 50-day average', 'Every 5 minutes', '0.8%', '0.05%', '22%']) {
            expect(practice).toContain(words);
        }
        expect(practice).toMatch(/25% pot.*50%|25% pot.*35%/);
        expect(text({ live, ...nothing })).not.toContain('Practice limits');

        const real = text({ live });
        for (const words of ['Most real money allowed£200.00', '25% of the fund', '0.5%', '2%', '3 a day', '£156.00']) {
            expect(real).toContain(words);
        }
        const unset = text({ live, rules: { ...rules, real: { ...rules.real, limit: null } } });
        expect(unset).toContain("Not set, so it can't buy");
        // Without prices there is no trigger price to show.
        expect(text(nothing)).not.toMatch(/NaN|undefined/);
    });

    it('offers changes only to people who can make them', () => {
        expect(text()).not.toContain('Pause buying');
        expect(text({ ...nothing, buying: false })).not.toContain('Start the practice run');
        expect(text({ canChange: true })).toContain('Pause buying');
        expect(text({ canChange: true, buying: false })).toContain('Resume buying');
        expect(text({ ...nothing, canChange: true, buying: false })).toContain('Start the practice run');
        expect(text({ ...nothing, live, canChange: true, buying: false })).not.toContain('Start the practice run');
        expect(text()).not.toContain('Change settings');
        expect(text({ canChange: true })).toContain('Change settings');
    });

    it('uses the saved average everywhere and says when settings are untested', () => {
        expect(text()).not.toContain("haven't been tested");
        const page = text({ rules: { ...rules, averageDays: 20 } });
        expect(page).toContain("haven't been tested");
        expect(page).toContain('above its 20-day average');
        expect(page.replace('tested ones were a 50-day average', '')).not.toContain('50-day');
    });

    it('lists exactly what will change and sends the units the server expects', () => {
        const before = current(rules);
        const after = { ...before, average_days: 100, sell_slip: 2.3 };
        expect(changes(before, before)).toEqual([]);
        expect(changes(before, after)).toEqual([
            'Days in the average: 50 days to 100 days',
            'Furthest below the price it will sell: 2% to 2.3%',
        ]);
        expect(payload(after)).toEqual({
            average_days: 100,
            size: 25,
            max_loss: 22,
            buys_per_day: 3,
            buy_slip: 50,
            sell_slip: 230,
        });
        const form = renderToStaticMarkup(<ChangeSettings rules={rules} live done={() => {}} />);
        expect(form.match(/type="number"/g)).toHaveLength(6);
        expect(form).toContain('LIVE_MAX_GBP');
    });
});
