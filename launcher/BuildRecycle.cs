using System;
using System.IO;
using System.Runtime.InteropServices;
namespace GameLauncher {
 internal static class BuildRecycle {
    [DllImport("shell32.dll",CharSet=CharSet.Unicode,ExactSpelling=true,PreserveSig=false)]
    static extern void SHCreateItemFromParsingName(string path,IntPtr context,ref Guid iid,out IntPtr item);
    [ComImport,Guid("947AAB5F-0A5C-4C13-B4D6-4BF7836FC9F8"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IFileOperation {
        void Advise();void Unadvise();void SetOperationFlags(uint flags);
        void SetProgressMessage();void SetProgressDialog();void SetProperties();void SetOwnerWindow(IntPtr hwnd);
        void ApplyPropertiesToItem();void ApplyPropertiesToItems();void RenameItem();void RenameItems();
        void MoveItem();void MoveItems();void CopyItem();void CopyItems();
        void DeleteItem(IntPtr item,IntPtr sink);
        void DeleteItems();void NewItem();void PerformOperations();
        void GetAnyOperationsAborted([MarshalAs(UnmanagedType.Bool)]out bool aborted);
    }
    public static bool Send(string path,IntPtr owner){
        var iid=new Guid("43826D1E-E718-42EE-BC55-A1E261C37BFE");
        IntPtr item=IntPtr.Zero;
        var op=(IFileOperation)Activator.CreateInstance(Type.GetTypeFromCLSID(new Guid("3AD05575-8857-4850-9277-11B85BDB8E09")));
        try{
            SHCreateItemFromParsingName(path,IntPtr.Zero,ref iid,out item);
            op.SetOwnerWindow(owner);
            // Recycle on delete, fail early, suppress shell UI. No permanent retry.
            op.SetOperationFlags(0x00080000|0x00100000|0x00000400|0x0010|0x0004|0x0200);
            op.DeleteItem(item,IntPtr.Zero);op.PerformOperations();
            bool cancelled;op.GetAnyOperationsAborted(out cancelled);
            return !cancelled&&!Directory.Exists(path);
        }finally{
            if(item!=IntPtr.Zero)Marshal.Release(item);
            Marshal.ReleaseComObject(op);
        }
    }
 }
}
