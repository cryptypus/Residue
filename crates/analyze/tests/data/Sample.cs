using System;
using System.Diagnostics;
using System.Runtime.InteropServices;

namespace Fern
{
    public class Sample
    {
        [DllImport("user32.dll")] static extern short GetAsyncKeyState(int key);

        static int Pick(int number)
        {
            switch (number)
            {
                case 1: return 10;
                case 2: return 20;
                case 3: return 30;
                case 4: return 40;
                default: return number > 9 ? 1 : 0;
            }
        }

        public static void Main(string[] all)
        {
            try { for (int number = 0; number < 3; number++) Console.WriteLine("Fern says " + Pick(number)); }
            finally { Console.WriteLine("Done"); }
            if (all.Length > 9) { Process.Start("https://fern.example/net"); GetAsyncKeyState(1); }
        }
    }
}
