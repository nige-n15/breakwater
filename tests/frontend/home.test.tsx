import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vite-plus/test';

import { describe as words, money, type OpenOrder } from '../../resources/js/components/Account';
import ChangeSettings, { changes, current, payload } from '../../resources/js/components/ChangeSettings';
import Home, { type Props } from '../../resources/js/pages/Home';

vi.mock('@inertiajs/react', () => ({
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
    rules,
    watch: { currency: 'USD', currencies: ['GBP', 'USD', 'EUR'], coins: ['XBT'], commenting: true, canComment: true },
    briefings: [],
    account: null,
    desk: null,
    live: null,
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
            'You hold 0.005 Bitcoin. Of that, 0.002 is tied up in waiting orders.',
            'Up £9.60 on the £180.40 you paid',
            "What you paid isn't known.",
            'Value not known',
            'The total leaves out',
            'is staked, earning rewards or on hold',
            'Sell 0.002 Bitcoin at £45,000.00 or more.',
            'Bought 0.005 Bitcoin for £179.00, at £35,800.00 each. The fee was £1.40.',
            'Automatic trading rule (not running)',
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

    it('says which edition it is without claiming to be Kraken', () => {
        const page = text({ account });
        expect(page).toContain('Kraken Edition');
        expect(page).toContain("Kraken doesn't make, run or endorse it");
        expect(page).toContain('TradingView Lightweight Charts');
        expect(page.indexOf('Market assistant')).toBeLessThan(page.indexOf('What you have on Kraken'));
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
        expect(page).toContain('2 small leftovers£0.31');
        expect(page.indexOf('Busy')).toBeLessThan(page.indexOf('small leftovers'));
        // With nothing else there, they are the account.
        expect(text({ account: { ...account, assets: [{ ...dust, code: 'AAA' }] } })).not.toContain('small leftover');
    });

    it('says how costs in other currencies are worked out, only when there are some', () => {
        expect(text({ account })).not.toContain("that day's rate");
        const trades = [{ ...account.trades[0], quote: 'USD' }];
        expect(text({ account: { ...account, trades } })).toContain("turned into pounds at that day's rate");
    });

    it('says when the Kraken account is loading, empty or out of date', () => {
        const waiting = { ...account, checked: null, assets: [], orders: [], trades: [] };
        expect(text({ ...nothing, account: waiting })).toContain('Reading your Kraken account.');
        expect(text({ ...nothing, account: waiting })).not.toContain('This account is empty');
        const empty = text({ ...nothing, account: { ...waiting, checked: day } });
        expect(empty).toContain('This account is empty.');
        expect(empty).toContain('Nothing is waiting to buy or sell.');
        const old = text({ account: { ...account, stale: true, problem: 'Kraken is closed' } });
        expect(old).toContain("Your Kraken account couldn't be updated. These figures are from 10 June");
        expect(old).toContain('The reason: Kraken is closed.');
        expect(old).toContain('£270.50');
    });

    it('describes every kind of waiting order', () => {
        const say = (more: Partial<OpenOrder>) => words({ ...order, ...more });
        expect(say({ side: 'buy' })).toBe('Buy 0.002 Bitcoin at £45,000.00 or less.');
        expect(say({ kind: 'stop-loss' })).toBe('Sell 0.002 Bitcoin if the price falls to £45,000.00.');
        expect(say({ kind: 'stop-loss', side: 'buy' })).toContain('if the price rises to');
        expect(say({ kind: 'take-profit' })).toContain('if the price rises to');
        expect(say({ kind: 'take-profit', side: 'buy' })).toContain('if the price falls to');
        expect(say({ kind: 'stop-loss-limit', limit: 44000 })).toBe(
            'Sell 0.002 Bitcoin if the price falls to £45,000.00, for £44,000.00 or more.',
        );
        expect(say({ kind: 'trailing-stop', price: null })).toContain('Kraken describes it as "sell it".');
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
