// Windows Installer 数据库只用于建包、查询及提取。没有安装或执行表中操作的入口。
// https://learn.microsoft.com/windows/win32/api/msiquery/nf-msiquery-msiopendatabasew
using System;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.Json;
using System.Collections.Generic;
using System.Runtime.InteropServices;

namespace AurigaChecks {
  public static class MsiDatabase {
    const string Lib = "msi.dll";
    const CharSet Wide = CharSet.Unicode;
    [DllImport(Lib, CharSet=Wide)] static extern uint MsiOpenDatabaseW(string path, IntPtr mode, out uint db);
    [DllImport(Lib, CharSet=Wide)] static extern uint MsiVerifyPackageW(string path);
    [DllImport(Lib)] static extern uint MsiCloseHandle(uint handle);
    [DllImport(Lib)] static extern uint MsiDatabaseCommit(uint db);
    [DllImport(Lib, CharSet=Wide)] static extern uint MsiDatabaseOpenViewW(uint db, string sql, out uint view);
    [DllImport(Lib)] static extern uint MsiViewExecute(uint view, uint args);
    [DllImport(Lib)] static extern uint MsiViewFetch(uint view, out uint record);
    [DllImport(Lib)] static extern uint MsiViewModify(uint view, int mode, uint record);
    [DllImport(Lib)] static extern uint MsiViewGetColumnInfo(uint view, int which, out uint record);
    [DllImport(Lib)] static extern uint MsiCreateRecord(uint fields);
    [DllImport(Lib)] static extern uint MsiRecordGetFieldCount(uint record);
    [DllImport(Lib)] static extern bool MsiRecordIsNull(uint record, uint field);
    [DllImport(Lib)] static extern int MsiRecordGetInteger(uint record, uint field);
    [DllImport(Lib)] static extern uint MsiRecordSetInteger(uint record, uint field, int value);
    [DllImport(Lib, CharSet=Wide)] static extern uint MsiRecordSetStringW(uint record, uint field, string text);
    [DllImport(Lib, CharSet=Wide)] static extern uint MsiRecordGetStringW(uint record, uint field, StringBuilder text, ref uint length);
    [DllImport(Lib, CharSet=Wide)] static extern uint MsiRecordSetStreamW(uint record, uint field, string file);
    [DllImport(Lib)] static extern uint MsiRecordReadStream(uint record, uint field, [Out] byte[] data, ref uint length);
    [DllImport(Lib)] static extern uint MsiRecordDataSize(uint record, uint field);
    [DllImport(Lib, CharSet=Wide)] static extern uint MsiGetSummaryInformationW(uint db, string file, uint updateCount, out uint handle);
    [DllImport(Lib, CharSet=Wide)] static extern uint MsiSummaryInfoSetPropertyW(uint handle, uint id, uint type, int number, ref long date, string text);
    [DllImport(Lib, CharSet=Wide)] static extern uint MsiSummaryInfoGetPropertyW(uint handle, uint id, out uint type, out int number, out long date, StringBuilder text, ref uint length);
    [DllImport(Lib)] static extern uint MsiSummaryInfoPersist(uint handle);

    sealed class Handle : IDisposable {
      public readonly uint Id;
      public Handle(uint id) {
        if (id == 0) throw new InvalidOperationException("Null Installer handle");
        Id = id;
      }
      public void Dispose() { Check(MsiCloseHandle(Id)); }
    }

    static void Check(uint status) {
      if (status != 0) throw new InvalidOperationException("Installer status " + status);
    }

    static Handle Query(uint db, string sql) {
      Check(MsiDatabaseOpenViewW(db, sql, out uint id));
      try { Check(MsiViewExecute(id, 0)); }
      catch { MsiCloseHandle(id); throw; }
      return new Handle(id);
    }

    static void SetSummary(uint db, JsonElement values) {
      Check(MsiGetSummaryInformationW(db, null, 20, out uint handle));
      using var summary = new Handle(handle);
      foreach (var field in values.EnumerateObject()) {
        uint id = uint.Parse(field.Name);
        uint type = id == 1 ? 2u : id == 12 || id == 13 ? 64u : field.Value.ValueKind == JsonValueKind.String ? 30u : 3u;
        long date = type == 64 ? long.Parse(field.Value.GetString()) : 0;
        int number = type == 2 || type == 3 ? field.Value.GetInt32() : 0;
        Check(MsiSummaryInfoSetPropertyW(handle, id, type, number, ref date, type == 30 ? field.Value.GetString() : null));
      }
      Check(MsiSummaryInfoPersist(handle));
    }

    static Dictionary<uint, object> Summary(uint db) {
      Check(MsiGetSummaryInformationW(db, null, 0, out uint handle));
      using var summary = new Handle(handle);
      var fields = new Dictionary<uint, object>();
      foreach (uint id in new uint[]{1,2,3,4,5,6,7,8,9,11,12,13,14,15,16,18,19}) {
        uint length = 2048;
        var buffer = new StringBuilder((int)length);
        Check(MsiSummaryInfoGetPropertyW(handle,id,out uint type,out int number,out long date,buffer,ref length));
        switch(type) {
          case 0: break;
          case 2: case 3: fields[id] = number; break;
          case 30: fields[id] = buffer.ToString(); break;
          case 64: fields[id] = date.ToString(); break;
          default: throw new InvalidDataException("Unsupported summary type");
        }
      }
      return fields;
    }

    static void AddRows(uint db, string name, JsonElement table) {
      if (name != "_Streams") {
        using var create = Query(db, table.GetProperty("create").GetString());
      }
      using var view = Query(db,"SELECT * FROM `" + name + "`");
      foreach (var row in table.GetProperty("rows").EnumerateArray()) {
        using var record = new Handle(MsiCreateRecord((uint)row.GetArrayLength()));
        uint n = 0;
        foreach (var value in row.EnumerateArray()) {
          ++n;
          switch(value.ValueKind) {
            case JsonValueKind.Null: break;
            case JsonValueKind.Number: Check(MsiRecordSetInteger(record.Id,n,value.GetInt32())); break;
            case JsonValueKind.String: Check(MsiRecordSetStringW(record.Id,n,value.GetString())); break;
            case JsonValueKind.Object:
              if (n != 2 || (name != "Binary" && name != "_Streams")) throw new InvalidDataException("Unexpected stream");
              Check(MsiRecordSetStreamW(record.Id,n,value.GetProperty("stream").GetString()));
              break;
            default: throw new InvalidDataException("Bad row type");
          }
        }
        Check(MsiViewModify(view.Id,1,record.Id));
      }
    }

    public static void Create(string path, string input) {
      if (File.Exists(path)) throw new IOException("Output exists");
      using var spec = JsonDocument.Parse(File.ReadAllText(input));
      Check(MsiOpenDatabaseW(path, (IntPtr)3, out uint db));
      using var database = new Handle(db);
      SetSummary(db,spec.RootElement.GetProperty("summary"));
      foreach (var table in spec.RootElement.GetProperty("tables").EnumerateObject()) {
        try { AddRows(db,table.Name,table.Value); }
        catch (Exception cause) { throw new InvalidOperationException("Create " + table.Name + " failed: " + cause.Message); }
      }
      Check(MsiDatabaseCommit(db));
    }

    static string Field(uint id, uint field) {
      uint size = 32768;
      var value = new StringBuilder((int)size);
      Check(MsiRecordGetStringW(id,field,value,ref size));
      return value.ToString();
    }

    static string[] Columns(uint view, int type) {
      Check(MsiViewGetColumnInfo(view,type,out uint id));
      using var record = new Handle(id);
      return Enumerable.Range(1,(int)MsiRecordGetFieldCount(id)).Select(n => Field(id,(uint)n)).ToArray();
    }

    // https://learn.microsoft.com/windows/win32/api/msiquery/nf-msiquery-msirecordreadstream
    static void Extract(uint id, uint field, string dest) {
      uint size = MsiRecordDataSize(id,field);
      if (size == 0 || size > 256 * 1024 * 1024) throw new InvalidDataException("Unexpected stream size");
      byte[] parts = new byte[65536];
      using var output = new FileStream(dest,FileMode.CreateNew, FileAccess.Write, FileShare.None);
      while (true) {
        uint count = (uint)parts.Length;
        Check(MsiRecordReadStream(id,field,parts,ref count));
        if (count == 0) break;
        output.Write(parts,0,(int)count);
        if (output.Length > size) throw new InvalidDataException("Unexpected data");
      }
      if (output.Length != size) throw new InvalidDataException("Truncated data");
    }

    sealed class Table {
      public string[] names { get; set; }
      public string[] types { get; set; }
      public List<object[]> rows { get; } = new List<object[]>();
    }

    static Table ReadTable(uint db, string name, string dest) {
      if (name.Length > 64 || name.Length == 0 || !name.All(c => char.IsAsciiLetterOrDigit(c) || c == '_'))
        throw new InvalidDataException("Unexpected table name");
      using var view = Query(db,"SELECT * FROM `" + name + "`");
      var table = new Table { names=Columns(view.Id,0), types=Columns(view.Id,1) };
      while (true) {
        uint result = MsiViewFetch(view.Id,out uint id);
        if (result == 259) break;
        Check(result);
        using var record = new Handle(id);
        var row = new object[table.names.Length];
        if (table.rows.Count > 1024) throw new InvalidDataException("Unexpected number of rows");
        for (uint n = 1; n <= row.Length; ++n) {
          if (MsiRecordIsNull(id,n)) continue;
          char type = char.ToLowerInvariant(table.types[n-1][0]);
          if (type == 'i') row[n-1] = MsiRecordGetInteger(id,n);
          else if (type == 'v') {
            // 永远不把包内给出的名称当作提取路径。
            string key = (string)row[0];
            if (name == "_Streams" && key == "\u0005SummaryInformation") {
              row[n-1] = "summary";
              continue;
            }
            string file = (name,key) switch {
              ("Binary","Maintenance") => "guard.dll",
              ("_Streams","Binary.Maintenance") => "binary-stream.dll",
              ("_Streams","auriga.cab") => "payload.cab",
              _ => throw new InvalidDataException("Unknown stream")
            };
            Extract(id,n,Path.Combine(dest,file));
            row[n-1] = file;
          } else row[n-1] = Field(id,n);
        }
        table.rows.Add(row);
      }
      return table;
    }

    public static void Read(string path, string dest) {
      Check(MsiVerifyPackageW(path));
      Check(MsiOpenDatabaseW(path,IntPtr.Zero,out uint db));
      using var database = new Handle(db);
      var tables = new Dictionary<string,Table>();
      foreach (var row in ReadTable(db,"_Tables",dest).rows) {
        string name = (string)row[0];
        tables.Add(name,ReadTable(db,name,dest));
      }
      tables.Add("_Streams", ReadTable(db,"_Streams",dest));
      var document = new { summary=Summary(db), tables };
      using var output = new FileStream(Path.Combine(dest,"tables.json"),FileMode.CreateNew,FileAccess.Write);
      JsonSerializer.Serialize(output,document);
    }
  }
}
