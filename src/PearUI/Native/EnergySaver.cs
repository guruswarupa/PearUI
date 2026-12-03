using System.Runtime.InteropServices;
using PearUI.Core;

namespace PearUI.Native;

/// <summary>
/// Reads and switches Windows 11's Energy Saver through the WNF state its Settings toggle uses. The rules, and why this
/// route, are in Core/EnergySaverState. Every call fails soft: any error reads as Unknown or "didn't take".
/// </summary>
internal static class EnergySaver
{
    [DllImport("ntdll.dll")]
    private static extern int NtQueryWnfStateData(ref ulong stateName, IntPtr typeId, IntPtr explicitScope,
        out uint changeStamp, out uint buffer, ref uint bufferSize);

    [DllImport("ntdll.dll")]
    private static extern int NtUpdateWnfStateData(ref ulong stateName, ref uint buffer, uint length, IntPtr typeId,
        IntPtr explicitScope, uint matchingChangeStamp, int checkStamp);

    public static SaverState Read()
    {
        try
        {
            ulong name = EnergySaverState.StateName;
            uint size = 4;
            int status = NtQueryWnfStateData(ref name, IntPtr.Zero, IntPtr.Zero, out _, out uint value, ref size);
            return EnergySaverState.Parse(status, size, value);
        }
        catch (Exception ex) when (ex is DllNotFoundException or EntryPointNotFoundException or SEHException)
        {
            return SaverState.Unknown;
        }
    }

    /// <summary>Switches Energy Saver and reads it back; true only when Windows now reports the state asked for.</summary>
    public static bool TrySet(bool on)
    {
        try
        {
            ulong name = EnergySaverState.StateName;
            uint value = EnergySaverState.ValueFor(on);
            if (NtUpdateWnfStateData(ref name, ref value, 4, IntPtr.Zero, IntPtr.Zero, 0, 0) != 0) return false;
        }
        catch (Exception ex) when (ex is DllNotFoundException or EntryPointNotFoundException or SEHException)
        {
            return false;
        }
        return EnergySaverState.Took(on ? SaverState.On : SaverState.Off, Read());
    }
}
