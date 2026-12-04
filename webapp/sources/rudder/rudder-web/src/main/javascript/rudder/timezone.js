/*
 * Adjust time component of the date to have the time of the given IANA timezone name, without updating the date Zone.
 * WARNING: this means the Date object is not with the right time. Temporal API is long awaited : https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/Temporal
 * Use toLocaleString() (without options) on this date object to obtain localized date with the provided timezone
 *
 * @param date the date we want change the timezone.
 * @param ianatz the timezone.
 * @param revertDiff Controls the conversion direction.
 *
 * By default, the date is converted from some timezone to the ianatz time zone.
 * When set to true, the conversion is reversed: from the iana time zone passed in parameter to UTC.
 *
 * Use cases:
 * Date coming from the datepicker, i.e. with browser timezone, I want to convert it server timezone.
 * changeTimezone(dateFromDatePicker, serverTimeZone, true) with change the date with the server timezone.
 */

export function changeTimezone(date, ianatz, revertDiff = false) {
    const invdate = new Date(date.toLocaleString('en-US', {
        timeZone: ianatz
    }))

    const diff = date.getTime() - invdate.getTime()
    if (revertDiff) return new Date(date.getTime() + diff);
    else return new Date(date.getTime() - diff);
}