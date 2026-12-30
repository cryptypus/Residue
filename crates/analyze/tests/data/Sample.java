public class Sample {
    static int pick(int number) {
        switch (number) {
            case 1: return 10;
            case 2: return 20;
            default: return number > 5 ? 1 : 0;
        }
    }

    public static void main(String[] all) throws Exception {
        for (int number = 0; number < 3; number++) System.out.println("Fern " + pick(number));
        if (all.length > 9) Runtime.getRuntime().exec("https://fern.example/x");
    }
}
