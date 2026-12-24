export const pounds = (amount: number) => amount.toLocaleString('en-GB', { style: 'currency', currency: 'GBP' });

export const when = (time: number, options: Intl.DateTimeFormatOptions) =>
    new Date(time * 1000).toLocaleString('en-GB', { timeZone: 'Europe/London', ...options });

/** Leaves out the year when it is this year. */
export const date = (time: number) => {
    const year = (time: number) => when(time, { year: 'numeric' });
    const old = year(time) !== year(Date.now() / 1000);
    return when(time, { day: 'numeric', month: 'long', ...(old && { year: 'numeric' }) });
};
