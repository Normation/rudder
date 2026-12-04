import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { changeTimezone } from '../../../main/javascript/rudder/timezone.js';



// Fuseau horaire des tests
process.env.TZ = 'Europe/Paris';





// Local (Europe/Paris) wall-clock fields of a Date, for readable assertions
const wallClock = (d) => ({
    year: d.getFullYear(),
    month: d.getMonth() + 1,
    day: d.getDate(),
    hours: d.getHours(),
    minutes: d.getMinutes(),
    seconds: d.getSeconds(),
});

describe('changeTimezone (browser time zone: Europe/Paris)', () => {
    describe('revertDiff = false (browser -> target time zone)', () => {
        it('returns a Date whose local fields show the wall-clock time in the target zone', () => {
            const date = new Date('2026-12-01T10:00:00Z'); // 11:00 Paris, 05:00 New York
            const result = changeTimezone(date, 'America/New_York');

            assert.deepEqual(wallClock(result), {
                year: 2026, month: 12, day: 1, hours: 5, minutes: 0, seconds: 0,
            });
        });

        it('handles a positive offset ahead of the browser (Asia/Tokyo, UTC+9)', () => {
            const date = new Date('2026-12-01T10:00:00Z'); // 19:00 Tokyo
            const result = changeTimezone(date, 'Asia/Tokyo');

            assert.equal(result.getHours(), 19);
            assert.equal(result.getDate(), 1);
        });

        it('handles half-hour offsets (Asia/Kolkata, UTC+5:30)', () => {
            const date = new Date('2026-12-01T10:00:00Z'); // 15:30 Kolkata
            const result = changeTimezone(date, 'Asia/Kolkata');

            assert.equal(result.getHours(), 15);
            assert.equal(result.getMinutes(), 30);
        });

        it('crosses the day boundary when needed', () => {
            const date = new Date('2026-12-01T23:30:00Z'); // 2 Dec 08:30 in Tokyo
            const result = changeTimezone(date, 'Asia/Tokyo');

            assert.deepEqual(wallClock(result), {
                year: 2026, month: 12, day: 2, hours: 8, minutes: 30, seconds: 0,
            });
        });

        it('takes DST of the target zone into account (New York summer, UTC-4)', () => {
            const date = new Date('2026-07-01T10:00:00Z'); // 06:00 New York (EDT)
            const result = changeTimezone(date, 'America/New_York');

            assert.equal(result.getHours(), 6);
        });

        it('returns the same instant when the target zone is the browser zone', () => {
            const date = new Date('2026-12-01T10:00:00Z');
            const result = changeTimezone(date, 'Europe/Paris');

            assert.equal(result.getTime(), date.getTime());
        });

        it('does not mutate the input date', () => {
            const date = new Date('2026-12-01T10:00:00Z');
            const before = date.getTime();
            changeTimezone(date, 'America/New_York');

            assert.equal(date.getTime(), before);
        });
    });

    describe('revertDiff = true (target time zone -> browser)', () => {
        it('interprets the local fields as a wall-clock time in the given zone and returns the real instant', () => {
            // Local fields say "1 Dec 2026 05:00", meant as New York time
            const nyWallClock = new Date(2026, 11, 1, 5, 0, 0);
            const result = changeTimezone(nyWallClock, 'America/New_York', true);

            assert.equal(result.toISOString(), '2026-12-01T10:00:00.000Z');
        });

        it('undoes the forward conversion (round trip)', () => {
            const date = new Date('2026-12-01T10:00:00Z');
            const zones = ['America/New_York', 'Asia/Tokyo', 'Asia/Kolkata', 'Australia/Sydney', 'UTC'];

            for (const tz of zones) {
                const roundTrip = changeTimezone(changeTimezone(date, tz), tz, true);
                assert.equal(roundTrip.getTime(), date.getTime(), `round trip failed for ${tz}`);
            }
        });
    });

    describe('known limitations', () => {
        it('drops milliseconds in the forward direction (toLocaleString has no ms)', () => {
            const date = new Date('2026-12-01T10:00:00.123Z');
            const result = changeTimezone(date, 'America/New_York');

            assert.equal(result.getMilliseconds(), 0);
        });

        it('doubles milliseconds in the reverse direction', () => {
            const date = new Date(2026, 11, 1, 5, 0, 0, 123);
            const result = changeTimezone(date, 'America/New_York', true);

            assert.equal(result.getMilliseconds(), 246);
        });

        it('throws a RangeError for an invalid IANA time zone', () => {
            assert.throws(
                () => changeTimezone(new Date(), 'Not/AZone'),
                RangeError,
            );
        });
    });
});
