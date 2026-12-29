import java.util.ArrayList;
import java.util.List;

/** Every instruction form the reader looks at, in Java 8 syntax; each JDK compiles it. */
public class Forms implements Runnable {
    static int count;
    long total;
    private int hidden;

    public void run() {
        count += 1;
        total = count;
        List<String> list = new ArrayList<String>();
        list.add("a" + count);
        Runnable one = this::run;
        Runnable two = () -> System.out.println(total);
        one.run();
        two.run();
        Object value = list;
        if (value instanceof List) {
            value = (Object) String[].class;
        }
        switch (count) {
            case 1:
            case 2:
            case 3:
                total = 1;
                break;
            case 1000:
                total = 2;
                break;
            default:
        }
        switch (value.toString()) {
            case "a":
            case "b":
                total++;
                break;
            default:
        }
        try {
            wait(1L);
        } catch (InterruptedException | IllegalStateException e) {
            throw new RuntimeException(e);
        } finally {
            total--;
        }
        switch (count) {
            case 1:
            case 2:
            case 3:
            case 4:
                total++;
                break;
            default:
        }
        int[][] grid = new int[2][3];
        for (int i = 0; i < 70000; i++) {
            grid[0][0] += i;
        }
    }

    /** Until Java 11 a nested class reaches a private member through a method javac adds. */
    class Reader {
        int read() {
            return hidden;
        }
    }
}
