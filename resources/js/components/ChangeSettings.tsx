import { router } from '@inertiajs/react';
import { useState } from 'react';

import type { Rules } from '../pages/Home';
import Icon from './Icon';
import Problem from './Problem';

// The server checks the same limits in src/http/handlers/settings.rs. `scale` turns a percent into its units.
const fields = [
    {
        key: 'average_days',
        label: 'Days in the average',
        unit: ' days',
        min: 5,
        max: 200,
        scale: 1,
        help: 'Fewer days reacts faster and trades more often.',
    },
    {
        key: 'size',
        label: 'Size of each buy',
        unit: '%',
        min: 5,
        max: 100,
        scale: 1,
        help: 'The share of the real fund it puts into Bitcoin.',
    },
    {
        key: 'max_loss',
        label: 'Loss limit',
        unit: '%',
        min: 5,
        max: 90,
        scale: 1,
        help: 'It sells everything after losing this much.',
    },
    {
        key: 'buys_per_day',
        label: 'Most tries at buying each day',
        unit: '',
        min: 1,
        max: 10,
        scale: 1,
        help: 'Only real money uses this.',
    },
    {
        key: 'buy_slip',
        label: 'Furthest above the price it will buy',
        unit: '%',
        min: 0.1,
        max: 2,
        scale: 100,
        help: 'Too low, and some buys will be missed.',
    },
    {
        key: 'sell_slip',
        label: 'Furthest below the price it will sell',
        unit: '%',
        min: 0.5,
        max: 10,
        scale: 100,
        help: 'Too low, and it may not sell in a crash.',
    },
] as const;

type Values = Record<(typeof fields)[number]['key'], number>;

const tested: Values = { average_days: 50, size: 25, max_loss: 22, buys_per_day: 3, buy_slip: 0.5, sell_slip: 2 };

export function current({ averageDays, maxLoss, real }: Rules): Values {
    return {
        average_days: averageDays,
        size: real.size,
        max_loss: maxLoss,
        buys_per_day: real.buysPerDay,
        buy_slip: real.buySlipPercent,
        sell_slip: real.sellSlipPercent,
    };
}

export function changes(before: Values, after: Values) {
    return fields
        .filter(({ key }) => before[key] !== after[key])
        .map(({ key, label, unit }) => `${label}: ${before[key]}${unit} to ${after[key]}${unit}`);
}

export function payload(values: Values) {
    return Object.fromEntries(fields.map(({ key, scale }) => [key, Math.round(values[key] * scale)]));
}

export default function ChangeSettings({ rules, live, done }: { rules: Rules; live: boolean; done: () => void }) {
    // Kept from when the form opened, so the page refreshing itself cannot change what is being reviewed.
    const [before] = useState(() => current(rules));
    const [typed, setTyped] = useState<Record<string, string>>(() =>
        Object.fromEntries(Object.entries(before).map(([key, value]) => [key, String(value)])),
    );
    const [checking, setChecking] = useState(false);
    const [saving, setSaving] = useState(false);
    const [errors, setErrors] = useState<Record<string, string>>({});
    const after = Object.fromEntries(fields.map(({ key }) => [key, Number(typed[key])])) as Values;
    const changed = changes(before, after);

    const save = () =>
        router.put('/settings', payload(after), {
            preserveScroll: true,
            onStart: () => setSaving(true),
            onFinish: () => setSaving(false),
            onSuccess: done,
            onError: (errors) => {
                setErrors(errors);
                setChecking(false);
            },
        });

    if (checking) {
        return (
            <section className="panel decides" role="alert">
                <h2>
                    <Icon shape="change" />
                    Save these changes?
                </h2>
                <ul className="changes">
                    {changed.map((change) => (
                        <li key={change}>{change}</li>
                    ))}
                </ul>
                <p>
                    {live
                        ? 'The next check uses them, so it may buy or sell with real money within five minutes.'
                        : 'They will be used from the next check, and when real trading starts.'}
                </p>
                <div className="actions">
                    <button className="button" disabled={saving} onClick={save}>
                        <Icon shape="save" />
                        {saving ? 'Saving…' : 'Save changes'}
                    </button>
                    <button className="plain" disabled={saving} onClick={() => setChecking(false)}>
                        <Icon shape="back" />
                        Go back
                    </button>
                </div>
            </section>
        );
    }

    return (
        <section className="panel decides">
            <h2>
                <Icon shape="change" />
                Change settings
            </h2>
            {Object.entries(errors).map(([key, why]) => (
                <Problem key={key}>Not saved. {why}</Problem>
            ))}
            <form
                className="settings"
                onSubmit={(event) => {
                    event.preventDefault();
                    setErrors({});
                    setChecking(true);
                }}
            >
                {fields.map(({ key, label, unit, min, max, scale, help }) => (
                    <div key={key}>
                        <label htmlFor={key}>
                            {label}
                            {unit === '%' && ' (%)'}
                        </label>
                        <input
                            id={key}
                            type="number"
                            inputMode="decimal"
                            required
                            min={min}
                            max={max}
                            step={1 / scale}
                            aria-describedby={`${key}-help`}
                            value={typed[key]}
                            onChange={(event) => setTyped({ ...typed, [key]: event.target.value })}
                        />
                        <p id={`${key}-help`} className="note">
                            {help} From {min} to {max}.
                        </p>
                    </div>
                ))}
                <p>
                    The most real money allowed isn&apos;t here. Change <b>LIVE_MAX_GBP</b> in Coolify.
                </p>
                <div className="actions">
                    <button className="button" disabled={!changed.length}>
                        <Icon shape="yes" />
                        Check changes
                    </button>
                    <button type="button" className="plain" onClick={done}>
                        <Icon shape="no" />
                        Cancel
                    </button>
                    <button
                        type="button"
                        className="plain"
                        onClick={() =>
                            setTyped(
                                Object.fromEntries(Object.entries(tested).map(([key, value]) => [key, String(value)])),
                            )
                        }
                    >
                        <Icon shape="undo" />
                        Fill in the tested settings
                    </button>
                </div>
            </form>
        </section>
    );
}
