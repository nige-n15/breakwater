import Icon from './Icon';

/** Phones offer the code by themselves when the box is marked like this. */
export default function CodeInput({
    label,
    letters = false,
    value,
    onChange,
}: {
    label: string;
    /** Recovery codes have letters, so they need the full keyboard. */
    letters?: boolean;
    value: string;
    onChange: (value: string) => void;
}) {
    return (
        <label>
            <Icon shape={letters ? 'key' : 'phone'} />
            {label}
            <input
                name="code"
                className="code"
                inputMode={letters ? 'text' : 'numeric'}
                autoComplete={letters ? 'off' : 'one-time-code'}
                autoCapitalize="characters"
                spellCheck={false}
                required
                value={value}
                onChange={(event) => onChange(event.target.value)}
            />
        </label>
    );
}
