const shapes = {
    bitcoin:
        'M9 5v14M7 5h7a3.4 3.4 0 0 1 0 7H9m5 0h.5a3.5 3.5 0 0 1 0 7H7M10.5 5V2.8M13.7 5V2.8M10.5 21.2V19M13.7 21.2V19',
    ethereum: 'm12 2.5 6 9.7-6 3.4-6-3.4zM6.5 15.8 12 21.5l5.5-5.7L12 19z',
    /** A stop-loss, which limits a loss. */
    shield: 'm12 3 7 2.8v5.4c0 4.4-2.9 7.9-7 9.8-4.1-1.9-7-5.4-7-9.8V5.8zM12 8v7m-3-3 3 3 3-3',
    /** Waits for the price to come down to a line, or up to one. */
    down: 'M12 4v11m-5-5 5 5 5-5M5 20h14',
    up: 'M12 20V9m-5 5 5-5 5 5M5 4h14',
    clock: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zm0 4.5V12l3 2',
    /** Coins coming in, or going out. */
    in: 'M18 6 7 17m0-8v8h8',
    out: 'M7 17 18 6m-8 0h8v8',
    /** Something happened by itself, or a person did it. */
    auto: 'M13 3 5 13.5h6L10 21l8.5-10.5H12z',
    person: 'M12 4a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM4.5 20.5a7.5 7.5 0 0 1 15 0',
    /** For the colour settings. */
    press: 'M6 7h12a3 3 0 0 1 3 3v4a3 3 0 0 1-3 3H6a3 3 0 0 1-3-3v-4a3 3 0 0 1 3-3zm2.5 5h7',
    talk: 'M4 5h16v11h-8l-5 4v-4H4z',
    coins: 'M9 5a5 5 0 1 0 0 10A5 5 0 0 0 9 5zm6.5 4.2a5 5 0 1 1-5 7.4',
};

export type Shape = keyof typeof shapes;

export default function Icon({ shape }: { shape: Shape }) {
    return (
        <svg viewBox="0 0 24 24" className="icon" aria-hidden="true">
            <path d={shapes[shape]} />
        </svg>
    );
}
